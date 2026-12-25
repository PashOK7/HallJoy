//! Resources in the running image. Loading a resource never runs it.
use super::{Handle, wide};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    os::windows::{
        fs::{MetadataExt, OpenOptionsExt},
        io::AsRawHandle,
    },
    path::PathBuf,
    ptr,
};
use windows_sys::Win32::{
    Foundation::WAIT_OBJECT_0,
    Security::{Cryptography::*, WinTrust::*},
    Storage::FileSystem::*,
    System::{
        LibraryLoader::*,
        Threading::{GetExitCodeProcess, WaitForSingleObject},
    },
    UI::{Shell::*, WindowsAndMessaging::SW_SHOWNORMAL},
};

fn binary(id: u16) -> io::Result<&'static [u8]> {
    // SAFETY: RT_RCDATA in the main module lives for the entire process.
    unsafe {
        let module = GetModuleHandleW(ptr::null());
        if module.is_null() {
            return Err(io::Error::last_os_error());
        }
        let info = FindResourceW(module, id as usize as _, 10usize as _);
        if info.is_null() {
            return Err(io::Error::last_os_error());
        }
        let len = SizeofResource(module, info);
        let data = LoadResource(module, info);
        if data.is_null() || len == 0 {
            return Err(io::Error::last_os_error());
        }
        let pointer = LockResource(data);
        if pointer.is_null() {
            return Err(io::Error::last_os_error());
        }
        Ok(std::slice::from_raw_parts(pointer.cast(), len as usize))
    }
}
pub(crate) fn legal(notices: bool) -> io::Result<&'static str> {
    std::str::from_utf8(binary(if notices { 134 } else { 133 })?)
        .map_err(|_| io::ErrorKind::InvalidData.into())
}

#[cfg(feature = "desktop")]
pub(crate) fn dependency_notices() -> io::Result<String> {
    // Only the explicit viewer action expands the appendix.
    let bytes =
        miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(binary(135)?, 4 * 1024 * 1024)
            .map_err(|_| io::ErrorKind::InvalidData)?;
    String::from_utf8(bytes).map_err(|_| io::ErrorKind::InvalidData.into())
}

const INSTALLER: &str = "ViGEmBus_1.22.0_x64_x86_arm64.exe";
const SHA256: [u8; 32] = [
    0x89, 0x22, 0x0a, 0x78, 0x65, 0x07, 0x6b, 0x34, 0x28, 0x92, 0xf9, 0x88, 0x65, 0xf3, 0x49, 0x9f,
    0xb7, 0xc4, 0xcf, 0xd6, 0x73, 0x15, 0x9e, 0x89, 0xd3, 0x52, 0xc3, 0x60, 0xfd, 0x01, 0x4c, 0x6a,
];

fn identity(bytes: &[u8]) -> io::Result<()> {
    if bytes.len() != 6278576 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut digest = [0; 32];
    // SAFETY: A fixed SHA-256 digest and a size-checked resource view.
    let code = unsafe {
        BCryptHash(
            BCRYPT_SHA256_ALG_HANDLE,
            ptr::null(),
            0,
            bytes.as_ptr(),
            bytes.len() as u32,
            digest.as_mut_ptr(),
            digest.len() as u32,
        )
    };
    if code < 0 || digest != SHA256 {
        return Err(io::Error::other("Unexpected ViGEmBus installer digest"));
    }
    Ok(())
}
fn trust(name: &[u16], file: &File) -> io::Result<()> {
    let mut info = WINTRUST_FILE_INFO {
        cbStruct: size_of::<WINTRUST_FILE_INFO>() as u32,
        pcwszFilePath: name.as_ptr(),
        hFile: file.as_raw_handle(),
        ..Default::default()
    };
    let mut request = WINTRUST_DATA {
        cbStruct: size_of::<WINTRUST_DATA>() as u32,
        dwUIChoice: WTD_UI_NONE,
        fdwRevocationChecks: WTD_REVOKE_NONE,
        dwUnionChoice: WTD_CHOICE_FILE,
        Anonymous: WINTRUST_DATA_0 { pFile: &mut info },
        dwStateAction: WTD_STATEACTION_VERIFY,
        dwProvFlags: WTD_CACHE_ONLY_URL_RETRIEVAL,
        ..Default::default()
    };
    let mut policy = WINTRUST_ACTION_GENERIC_VERIFY_V2;
    // SAFETY: info, its path and the file lock outlive both synchronous calls.
    let status = unsafe {
        let result = WinVerifyTrust(
            ptr::null_mut(),
            &mut policy,
            ptr::from_mut(&mut request).cast(),
        );
        request.dwStateAction = WTD_STATEACTION_CLOSE;
        WinVerifyTrust(
            ptr::null_mut(),
            &mut policy,
            ptr::from_mut(&mut request).cast(),
        );
        result
    };
    if status != 0 {
        return Err(io::Error::from_raw_os_error(status));
    }
    Ok(())
}
struct Installer {
    directory: PathBuf,
    guard: Option<File>,
    copy: Option<File>,
    owned: bool,
}
impl Drop for Installer {
    fn drop(&mut self) {
        drop(self.copy.take());
        if self.owned {
            let _ = fs::remove_file(self.directory.join(INSTALLER));
        }
        drop(self.guard.take());
        let _ = fs::remove_dir(&self.directory);
    }
}

impl Installer {
    fn prepare() -> io::Result<Self> {
        let bytes = binary(132)?;
        identity(bytes)?;
        let mut nonce = [0; 16];
        if unsafe {
            BCryptGenRandom(
                ptr::null_mut(),
                nonce.as_mut_ptr(),
                16,
                BCRYPT_USE_SYSTEM_PREFERRED_RNG,
            )
        } < 0
        {
            return Err(io::Error::other("Temporary name unavailable"));
        }
        let tmp = std::env::temp_dir();
        let directory = tmp.join(format!("HallJoy-ViGEm-{:032X}", u128::from_ne_bytes(nonce)));
        if !directory.is_absolute() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        fs::create_dir(&directory)?;
        let mut setup = Self {
            directory,
            guard: None,
            copy: None,
            owned: false,
        };
        let guard = OpenOptions::new()
            .access_mode(FILE_READ_ATTRIBUTES)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
            .open(&setup.directory)?;
        let attrs = guard.metadata()?.file_attributes();
        if attrs & (FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_REPARSE_POINT)
            != FILE_ATTRIBUTE_DIRECTORY
        {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        setup.guard = Some(guard);
        let path = setup.directory.join(INSTALLER);
        let mut output = OpenOptions::new()
            .create_new(true)
            .write(true)
            .share_mode(FILE_SHARE_READ)
            .open(&path)?;
        setup.owned = true;
        output.write_all(bytes)?;
        output.sync_all()?;
        // Keep a bridging handle that denies deletion while switching from
        // writable to immutable. The final comparison is under the read lock.
        let bridge = OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
            .open(&path)?;
        drop(output);
        let mut locked = OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ)
            .open(&path)?;
        drop(bridge);
        if locked.metadata()?.len() != bytes.len() as u64 {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let mut data = [0; 16384];
        for b in bytes.chunks(data.len()) {
            locked.read_exact(&mut data[..b.len()])?;
            if &data[..b.len()] != b {
                return Err(io::ErrorKind::InvalidData.into());
            }
        }
        use std::io::Seek;
        locked.rewind()?;
        trust(&wide(&path)?, &locked)?;
        let _probe = OpenOptions::new()
            .access_mode(
                windows_sys::Win32::Foundation::GENERIC_READ
                    | windows_sys::Win32::Foundation::GENERIC_EXECUTE,
            )
            .share_mode(FILE_SHARE_READ | FILE_SHARE_DELETE)
            .open(&path)?;
        setup.copy = Some(locked);
        Ok(setup)
    }
    fn launch(&self) -> io::Result<Outcome> {
        let name = wide(self.directory.join(INSTALLER))?;
        let folder = wide(&self.directory)?;
        let mut request = SHELLEXECUTEINFOW {
            cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
            lpVerb: windows_sys::core::w!("runas"),
            lpFile: name.as_ptr(),
            lpDirectory: folder.as_ptr(),
            nShow: SW_SHOWNORMAL,
            ..Default::default()
        };
        // SAFETY: All strings are nul-terminated and live for the duration
        // of this synchronous call. No shell command or arguments involved.
        let setup = unsafe {
            if ShellExecuteExW(&mut request) == 0 {
                return Err(io::Error::last_os_error());
            }
            Handle::take(request.hProcess)?
        };
        let mut exit = 0;
        if unsafe { WaitForSingleObject(setup.get(), 1200000) } != WAIT_OBJECT_0 {
            return Err(io::ErrorKind::TimedOut.into());
        }
        if unsafe { GetExitCodeProcess(setup.get(), &mut exit) } == 0 {
            return Err(io::Error::last_os_error());
        }
        match exit {
            0 => Ok(Outcome::Ready),
            1641 | 3010 => Ok(Outcome::Reboot),
            n => Err(io::Error::from_raw_os_error(n as i32)),
        }
    }
}
/// Legacy UAP payloads are never part of a native release. A missing
/// resource table must fail the audit, just like an unexpected payload.
pub(crate) fn require_native_image() -> io::Result<()> {
    identity(binary(132)?)?;
    // SAFETY: integer resource names and RT_RCDATA refer to this module.
    unsafe {
        let module = GetModuleHandleW(ptr::null());
        if module.is_null() {
            return Err(io::Error::last_os_error());
        }
        for id in [130usize, 131] {
            if !FindResourceW(module, id as _, 10usize as _).is_null() {
                return Err(io::Error::other("legacy UAP image present"));
            }
            let error = io::Error::last_os_error();
            if error.raw_os_error()
                != Some(windows_sys::Win32::Foundation::ERROR_RESOURCE_NAME_NOT_FOUND as i32)
            {
                return Err(error);
            }
        }
    }
    Ok(())
}

pub(crate) fn verify() -> io::Result<()> {
    for doc in [false, true] {
        if legal(doc)?.is_empty() {
            return Err(io::ErrorKind::InvalidData.into());
        }
    }
    drop(Installer::prepare()?);
    Ok(())
}

pub(crate) enum Outcome {
    Ready,
    Reboot,
}

/// Called from the explicit Install ViGEmBus action on a background thread.
pub(crate) fn install() -> io::Result<Outcome> {
    use windows_sys::Win32::System::Com::{
        COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize,
    };
    let setup = Installer::prepare()?;
    let status = unsafe { CoInitializeEx(ptr::null_mut(), COINIT_APARTMENTTHREADED as u32) };
    if status < 0 {
        return Err(io::Error::from_raw_os_error(status));
    }
    let result = setup.launch();
    unsafe {
        CoUninitialize();
    }
    result
}
#[test]
fn rejects_non_installer_without_running_anything() {
    assert!(identity(&[]).is_err());
    assert!(identity(&vec![0; 6278576]).is_err());
}
