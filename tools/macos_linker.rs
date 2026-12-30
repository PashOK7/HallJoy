//! Pass the arguments of rustc to the macOS linker of the Rust toolchain.
//!
//! A long list of arguments arrives in a file. On Windows the linker reads that
//! file by Unix rules and drops the backslashes of every path, so this program
//! writes the same list with forward slashes, which Windows accepts as well.
use std::{env, fs, path::PathBuf, process::{Command, ExitCode}};

/// One argument per line. A backslash protects a space, a quote or another backslash.
fn read(text: &str) -> Vec<String> {
    text.lines().filter(|line| !line.is_empty()).map(|line| {
        let line = line.strip_prefix('"').and_then(|line| line.strip_suffix('"')).unwrap_or(line);
        let mut out = String::new();
        let mut chars = line.chars().peekable();
        while let Some(c) = chars.next() {
            match chars.peek() {
                Some(&next) if c == '\\' && matches!(next, '\\' | ' ' | '"') => { out.push(next); chars.next(); }
                _ => out.push(c),
            }
        }
        out
    }).collect()
}

fn write(arguments: &[String], windows: bool) -> String {
    arguments.iter().map(|argument| {
        let argument = if windows { argument.replace('\\', "/") } else { argument.replace('\\', "\\\\") };
        format!("\"{}\"\n", argument.replace('"', "\\\""))
    }).collect()
}

fn main() -> ExitCode {
    let linker = env::var_os("HALLJOY_RUST_LLD").expect("HALLJOY_RUST_LLD names the linker");
    let mut arguments = Vec::new();
    let mut folder: Option<PathBuf> = None;
    for argument in env::args().skip(1) {
        if let Some(file) = argument.strip_prefix('@') {
            arguments.extend(read(&fs::read_to_string(file).expect("read the linker arguments")));
            folder = PathBuf::from(file).parent().map(PathBuf::from);
        } else {
            arguments.push(argument);
        }
    }
    // The flavor selects the program and must stay on the command line.
    if arguments.first().is_some_and(|first| first == "-flavor") { arguments.drain(..2); }
    let list = folder.unwrap_or_else(env::temp_dir).join(format!("halljoy-linker-{}", std::process::id()));
    fs::write(&list, write(&arguments, cfg!(windows))).expect("write the linker arguments");
    let result = Command::new(linker).args(["-flavor", "darwin"]).arg(format!("@{}", list.display())).status();
    let _ = fs::remove_file(&list);
    if result.expect("start the linker").success() { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_paths_survive_both_ways_of_writing_them() {
        let expected = "\"F:/data/my files/a.o\"\n\"-dead_strip\"\n";
        for text in ["F:\\\\data\\\\my\\ files\\\\a.o\n-dead_strip\n", "\"F:\\data\\my files\\a.o\"\r\n-dead_strip\r\n",
            "F:\\data\\my files\\a.o\n-dead_strip"] {
            assert_eq!(write(&read(text), true), expected, "{text}");
        }
    }

    #[test]
    fn other_systems_keep_their_paths() {
        assert_eq!(write(&read("/tmp/my\\ files/a.o\n"), false), "\"/tmp/my files/a.o\"\n");
    }
}
