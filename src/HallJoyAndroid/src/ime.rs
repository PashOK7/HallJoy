//! Android may queue edits from the previous IME after a focus change.
//! Only the live field may consume composition or submit events.
#[derive(Debug, PartialEq, Eq)]
pub enum Signal<'a> {
    Remove(i32),
    Change(i32),
    Reset,
    Hide,
    Done,
    Mark(&'a str),
    Commit(&'a str),
    Delete(u16, u16),
}

pub fn parse(input: &str, session: i32) -> Option<Signal<'_>> {
    if input == "reset" {
        return Some(Signal::Reset);
    }
    let (channel, data) = input.split_once(':')?;
    if channel == "remove" || channel == "change" {
        let id = data.parse::<i32>().ok()?;
        if id < 0 {
            return None;
        }
        return Some(if channel == "remove" {
            Signal::Remove(id)
        } else {
            Signal::Change(id)
        });
    }
    if session <= 0 || channel.parse::<i32>().ok()? != session {
        return None;
    }
    if data == "done" {
        return Some(Signal::Done);
    }
    if data == "hide" {
        return Some(Signal::Hide);
    }
    let (kind, value) = data.split_once(':')?;
    if value.len() > 4 * 4096 || value.chars().any(char::is_control) {
        return None;
    }
    match kind {
        "mark" => Some(Signal::Mark(value)),
        "text" => Some(Signal::Commit(value)),
        "delete" => {
            let (left, right) = value.split_once(':')?;
            let (a, b) = (left.parse().ok()?, right.parse().ok()?);
            (a <= 256 && b <= 256).then_some(Signal::Delete(a, b))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn commits_unicode_composition_only_to_its_original_field() {
        assert_eq!(parse("7:mark:こん", 7), Some(Signal::Mark("こん")));
        assert_eq!(
            parse("7:text:Клавиши: 🎹", 7),
            Some(Signal::Commit("Клавиши: 🎹"))
        );
        assert_eq!(parse("7:text:", 7), Some(Signal::Commit("")));
        assert_eq!(parse("7:text:late", 8), None);
        assert_eq!(parse("0:text:old", 0), None);
        assert_eq!(parse("7:done", 7), Some(Signal::Done));
        assert_eq!(parse("7:hide", 7), Some(Signal::Hide));
    }
    #[test]
    fn controls_are_bounded_and_device_events_work_without_an_editor() {
        assert_eq!(parse("remove:42", 0), Some(Signal::Remove(42)));
        assert_eq!(parse("change:1", 0), Some(Signal::Change(1)));
        assert_eq!(parse("reset", 0), Some(Signal::Reset));
        assert_eq!(parse("1:delete:2:1", 1), Some(Signal::Delete(2, 1)));
        for s in [
            "1:delete:257:1",
            "1:delete:1:-1",
            "1:delete:1:0:1",
            "1:text:bad\n",
            "remove:-1",
            "remove:3:2",
        ] {
            assert_eq!(parse(s, 1), None);
        }
        assert_eq!(parse(&format!("1:text:{}", "🎹".repeat(4097)), 1), None);
    }
}
