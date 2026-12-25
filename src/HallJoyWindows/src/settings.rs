//! Windows keeps existing portable, per-user and migrated profile locations.
//! All profile parsing, recovery, publication and reset live in the shared store.
use crate::profiles::read_profile;
use halljoy_mapping::{gamepad_profile::ProfileDocument,profile_files::publish};
use std::{
    ffi::OsString, fs, io,
    os::windows::{ffi::{OsStrExt,OsStringExt},fs::MetadataExt},
    path::{Path,PathBuf}, ptr,
};
use windows_sys::Win32::{
    Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT,
    System::Com::CoTaskMemFree,
    UI::{Shell::{FOLDERID_LocalAppData,SHGetKnownFolderPath},WindowsAndMessaging::CharLowerBuffW},
};

fn installation() -> Option<PathBuf> {
    Some(std::env::current_exe().ok()?.parent()?.to_path_buf())
}

fn local_folder() -> Option<PathBuf> {
    let mut path = ptr::null_mut();
    // SAFETY: the returned path is NUL-terminated. The shell uses the COM allocator.
    unsafe {
        if SHGetKnownFolderPath(&FOLDERID_LocalAppData,0,ptr::null_mut(),&mut path) < 0 || path.is_null() {
            return None;
        }
        let mut n=0;
        while *path.add(n) != 0 { n+=1; }
        let home = PathBuf::from(OsString::from_wide(std::slice::from_raw_parts(path,n)));
        CoTaskMemFree(path.cast());
        home.is_absolute().then(|| home.join("HallJoy"))
    }
}

fn plain(m: &fs::Metadata) -> bool { m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0 }

fn portable(dir:&Path) -> bool {
    if !dir.join("HallJoy.portable").symlink_metadata().is_ok_and(|m| m.is_file() && plain(&m)) {
        return false;
    }
    // A create-new probe cannot overwrite or remove an unrelated file.
    let f=dir.join(format!(".halljoy-writable-{}.tmp",std::process::id()));
    let Ok(probe)=fs::File::create_new(&f) else { return false; };
    drop(probe);
    fs::remove_file(f).is_ok()
}

pub(crate) fn default_directory() -> Option<PathBuf> {
    let dir=installation()?;
    if portable(&dir) { Some(dir) } else { local_folder() }
}

fn source_key(dir:&Path) -> String {
    let mut hash=1469598103934665603u64;
    for mut unit in dir.as_os_str().encode_wide() {
        // Match the existing per-UTF16-unit migration ledger exactly.
        unsafe { CharLowerBuffW(&mut unit, 1); }
        hash = (hash ^ u64::from(unit)).wrapping_mul(1099511628211);
    }
    format!("{hash:016X}")
}

fn directory(dir:&Path) -> io::Result<()> {
    if !dir.try_exists()? { fs::create_dir(dir)?; }
    let m=dir.symlink_metadata()?;
    if !m.is_dir() || !plain(&m) { return Err(io::ErrorKind::InvalidData.into()); }
    Ok(())
}

fn collect(root:&Path) -> io::Result<Vec<PathBuf>> {
    let mut out=Vec::new();
    let mut stack=Vec::new();
    for dir in ["GlobalProfiles","Layouts","CurvePresets"] {
        if root.join(dir).try_exists()? { stack.push(PathBuf::from(dir)); }
    }
    for leaf in ["settings.ini","bindings.ini"] {
        if root.join(leaf).try_exists()? {out.push(leaf.into());}
    }
    while let Some(sub) = stack.pop() {
        let m=root.join(&sub).symlink_metadata()?;
        if !plain(&m) || !m.is_dir() { return Err(io::ErrorKind::InvalidData.into()); }
        for entry in fs::read_dir(root.join(&sub))? {
            let entry=entry?;
            let relative=sub.join(entry.file_name());
            let m=entry.metadata()?;
            if !plain(&m) {return Err(io::ErrorKind::InvalidData.into());}
            if m.is_dir() { stack.push(relative); }
            else if m.is_file() && !entry.file_name().to_string_lossy().contains(".halljoy-new-") {
                out.push(relative);
            }
        }
    }
    Ok(out)
}

fn destination(root:&Path, relative:&Path) -> io::Result<PathBuf> {
    let mut target=root.to_owned();
    for item in relative.parent().ok_or(io::ErrorKind::InvalidInput)?.components() {
        let std::path::Component::Normal(name)=item else {return Err(io::ErrorKind::InvalidInput.into());};
        target.push(name);
        directory(&target)?;
    }
    Ok(target.join(relative.file_name().ok_or(io::ErrorKind::InvalidInput)?))
}

fn marker(bytes:&[u8], kind:&str) -> io::Result<ProfileDocument> {
    let data=ProfileDocument::parse(bytes).map_err(|_|io::ErrorKind::InvalidData)?;
    if data.get("HallJoyPersistence","Kind")!=Some(kind)
        || data.get("HallJoyPersistence","SchemaVersion")!=Some("1") {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(data)
}

fn complete(doc:&ProfileDocument, section:&str, source:&str) -> bool {
    doc.get(section,"Complete")==Some("1") &&
        doc.get(section,"SourceRoot").is_some_and(|p| p.eq_ignore_ascii_case(source))
}

fn migrate(from:&Path,to:&Path) -> io::Result<()> {
    directory(to)?;
    if from == to || from.canonicalize()? == to.canonicalize()? {return Ok(());}
    let source=from.to_str().ok_or(io::ErrorKind::InvalidData)?;
    let key=source_key(from);
    let old=to.join(format!(".migration-from-exe-{key}.ini"));
    if let Some(data)=read_profile(&old,false)?
        && complete(&marker(&data,"DataMigration")?,"Migration",source) {return Ok(());}
    let section=format!("Source-{key}");
    let location=to.join(".internal");
    let ledger=location.join("migrations.ini");
    if location.try_exists()? {directory(&location)?;}
    let before=read_profile(&ledger,false)?;
    let mut document=if let Some(bytes)=&before {
        let doc=marker(bytes,"DataMigrationLedger")?;
        if complete(&doc,&section,source) {return Ok(());}
        doc
    } else {ProfileDocument::default()};
    let list=collect(from)?;
    if list.is_empty(){return Ok(());}
    let backup=PathBuf::from("MigrationBackups").join(format!("legacy-{key}"));
    for relative in list {
        let target=destination(to,&relative)?;
        if target.try_exists()? {continue;}
        let path=from.join(&relative);
        let metadata=path.symlink_metadata()?;
        if !plain(&metadata)||!metadata.is_file() {return Err(io::ErrorKind::InvalidData.into());}
        let bytes=read_profile(&path,true)?.ok_or(io::ErrorKind::NotFound)?;
        let copy=destination(to,&backup.join(&relative))?;
        if !copy.try_exists()? {publish(&copy,&bytes,false)?;}
        if read_profile(&copy,true)?.as_deref()!=Some(bytes.as_slice()) ||
            read_profile(&path,true)?.as_deref()!=Some(bytes.as_slice()) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        publish(&target,&bytes,false)?;
        if read_profile(&target,true)?.as_deref()!=Some(bytes.as_slice()) {
            return Err(io::ErrorKind::InvalidData.into());
        }
    }
    directory(&location)?;
    document.set("HallJoyPersistence","SchemaVersion","1");
    document.set("HallJoyPersistence","Kind","DataMigrationLedger");
    document.set(&section,"SourceRoot",source);
    document.set(&section,"Complete","1");
    let data=document.serialize();
    if !complete(&marker(&data,"DataMigrationLedger")?,&section,source) ||
        read_profile(&ledger,false)?!=before {return Err(io::ErrorKind::InvalidData.into());}
    publish(&ledger,&data,before.is_some())
}

pub(crate) fn migrate_settings(root:&Path) -> io::Result<()> {
    migrate(&installation().ok_or(io::ErrorKind::NotFound)?,root)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn portable_marker_and_one_time_move_preserve_the_owner_copy() -> io::Result<()> {
        let root=std::env::temp_dir().join(format!("hj-legacy-{}-{}",std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        fs::create_dir(&root)?;
        let from=root.join("Старая папка");
        let to=root.join("данные");
        fs::create_dir(&from)?;
        fs::create_dir(&to)?;
        assert!(!portable(&from));
        fs::write(from.join("HallJoy.portable"),[])?;
        assert!(portable(&from));
        fs::write(from.join("settings.ini"),b"stale")?;
        fs::write(to.join("settings.ini"),b"current")?;
        fs::create_dir(from.join("GlobalProfiles"))?;
        let file="GlobalProfiles/Test.settings.ini";
        fs::write(from.join(file),b"profile")?;
        migrate(&from,&to)?;
        assert_eq!(fs::read(to.join("settings.ini"))?,b"current");
        assert_eq!(fs::read(from.join(file))?,fs::read(to.join(file))?);
        assert_eq!(fs::read(to.join("MigrationBackups").join(format!("legacy-{}",source_key(&from))).join(file))?,b"profile");
        fs::remove_file(to.join(file))?;
        migrate(&from,&to)?;
        assert!(!to.join(file).exists());
        fs::remove_dir_all(root)
    }
}
