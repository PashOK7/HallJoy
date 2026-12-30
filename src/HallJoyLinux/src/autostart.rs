use std::{env, fs, io, path::Path};

use crate::store;

const OWNER: &str = "X-HallJoy-Autostart=true";
const FILE: &str = "halljoy-start.desktop";

#[cfg(feature = "appimage")]
fn launcher() -> io::Result<std::path::PathBuf> {
    use std::{io::Read, os::unix::fs::PermissionsExt, path::PathBuf};
    let missing = || store::invalid("Cannot locate the original HallJoy AppImage.");
    let path = PathBuf::from(env::var_os("APPIMAGE").ok_or_else(missing)?);
    let dir = PathBuf::from(env::var_os("APPDIR").ok_or_else(missing)?);
    if !path.is_absolute() || !dir.is_absolute() || env::current_exe()? != dir.join("AppRun").canonicalize()? {
        return Err(missing());
    }
    let metadata = path.metadata()?;
    if !metadata.is_file() || metadata.permissions().mode() & 0o111 == 0 { return Err(missing()); }
    let mut magic = [0; 11];
    fs::File::open(&path)?.read_exact(&mut magic)?;
    if &magic[..4] != b"\x7fELF" || &magic[8..] != b"AI\x02" { return Err(missing()); }
    Ok(path)
}

#[cfg(not(feature = "appimage"))]
fn launcher() -> io::Result<std::path::PathBuf> { env::current_exe() }

fn entry(executable: &Path) -> io::Result<String> {
    let path = executable
        .to_str()
        .filter(|path| !path.contains('=') && !path.chars().any(char::is_control))
        .ok_or_else(|| store::invalid("The executable path cannot be stored in a desktop entry."))?;
    let mut command = String::new();
    for ch in path.chars() {
        // Desktop Entry string escaping is applied before unquoting Exec.
        match ch {
            '\\' => command.push_str(r"\\\\"),
            '"' | '$' | '\u{60}' => {
                command.push_str(r"\\");
                command.push(ch);
            }
            '%' => command.push_str("%%"),
            _ => command.push(ch),
        }
    }
    Ok(format!(
        "[Desktop Entry]\nType=Application\nName=HallJoy\nExec=\"{command}\" --startup\n\
         Terminal=false\n{OWNER}\n"
    ))
}

fn managed(path: &Path) -> io::Result<bool> {
    match fs::read_to_string(path) {
        Ok(contents) => Ok(contents.lines().any(|line| line == OWNER)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

fn file(config: &Path) -> std::path::PathBuf {
    config.join("autostart").join(FILE)
}

pub fn enabled(config: &Path) -> io::Result<bool> {
    managed(&file(config))
}

pub fn set(config: &Path, enabled: bool) -> io::Result<()> {
    let path = file(config);
    let managed = managed(&path)?;
    if enabled {
        let contents = entry(&launcher()?)?;
        // Existing entries without our marker are left in the user's control.
        store::write(&path, contents.as_bytes(), managed)
    } else if managed {
        fs::remove_file(path)
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_a_path_without_shell_interpretation() {
        let text = entry(Path::new(r#"/tmp/Hall Joy\50% "$"/halljoy"#)).unwrap();
        assert!(text.contains(r#"Exec="/tmp/Hall Joy\\\\50%% \\"\\$\\"/halljoy""#));
        assert!(text.lines().any(|line| line.starts_with("Exec=") && line.ends_with(" --startup")));
        assert!(text.lines().any(|line| line == OWNER));
        assert!(entry(Path::new("/tmp/line\nbreak")).is_err());
    }
}
