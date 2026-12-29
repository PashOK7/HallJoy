use std::{env, ffi::OsString, fs, io, path::{Path, PathBuf}};

use crate::store;

const OWNER: &str = "X-HallJoy-Autostart=true";
const FILE: &str = "halljoy-start.desktop";

/// The file that starts this copy again. An AppImage runs from a temporary
/// mount that disappears on exit, so its own file is used instead.
pub fn program() -> io::Result<PathBuf> {
    let executable = env::current_exe()?;
    Ok(appimage(&executable, env::var_os("APPDIR"), env::var_os("APPIMAGE")).unwrap_or(executable))
}

/// Both variables may be inherited from another AppImage that started HallJoy.
fn appimage(executable: &Path, mount: Option<OsString>, image: Option<OsString>) -> Option<PathBuf> {
    let mount = fs::canonicalize(mount?).ok()?;
    let image = PathBuf::from(image?);
    (executable.starts_with(mount) && image.is_absolute() && image.is_file()).then_some(image)
}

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
        let contents = entry(&program()?)?;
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

    #[test]
    fn restarts_an_appimage_by_its_file_and_ignores_a_foreign_one() {
        let executable = env::current_exe().unwrap();
        let folder = executable.parent().unwrap().as_os_str().to_owned();
        let image = executable.as_os_str().to_owned();
        assert_eq!(appimage(&executable, Some(folder.clone()), Some(image.clone())), Some(executable.clone()));
        assert_eq!(appimage(Path::new("/usr/bin/halljoy-linux"), Some(folder.clone()), Some(image)), None);
        assert_eq!(appimage(&executable, Some(folder.clone()), Some("/missing/HallJoy.AppImage".into())), None);
        assert_eq!(appimage(&executable, Some(folder), None), None);
    }
}
