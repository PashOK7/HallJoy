//! Validation shared by the inline Windows and Linux overlay editors.
//! Incomplete drafts are permitted during editing but never committed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Port,
    Hex,
}
impl Field {
    pub fn draft(self, text: &str) -> bool {
        let hex = self == Self::Hex;
        text.len() <= if hex { 7 } else { 5 }
            && text.bytes().enumerate().all(|(i, c)| {
                c.is_ascii_digit() || (hex && (c.is_ascii_hexdigit() || (i == 0 && c == b'#')))
            })
    }
    pub fn value(self, text: &str) -> Option<u32> {
        if !self.draft(text) {
            return None;
        }
        match self {
            Self::Port => text.parse::<u16>().ok().filter(|v| *v != 0).map(u32::from),
            Self::Hex => {
                let digits = text.strip_prefix('#').unwrap_or(text);
                if digits.len() != 6 {
                    return None;
                }
                u32::from_str_radix(digits, 16).ok()
            }
        }
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn halljoy_overlay_field_v1(
    text: *const u16,
    len: usize,
    hex: u32,
    commit: u32,
) -> u32 {
    if len > 7 || text.is_null() {
        return u32::MAX;
    }
    let mut buffer = [0; 7];
    // The host passes a live UTF-16 view. Accept only the ASCII subset.
    for (out, &code) in buffer
        .iter_mut()
        .zip(unsafe { std::slice::from_raw_parts(text, len) })
    {
        if code > 127 {
            return u32::MAX;
        }
        *out = code as u8;
    }
    let Ok(s) = std::str::from_utf8(&buffer[..len]) else {
        return u32::MAX;
    };
    let field = if hex == 0 { Field::Port } else { Field::Hex };
    if commit == 0 && field.draft(s) {
        return 0;
    }
    field.value(s).unwrap_or(u32::MAX)
}

#[test]
fn desktop_edit_and_commit_have_identical_limits() {
    fn win(s: &str, field: Field, commit: bool) -> u32 {
        let buf = s.encode_utf16().collect::<Vec<_>>();
        unsafe {
            halljoy_overlay_field_v1(
                buf.as_ptr(),
                buf.len(),
                (field == Field::Hex).into(),
                commit.into(),
            )
        }
    }
    for value in [
        "", "1", "00001", "0", "65535", "65536", "99999", "-1", "+1", "000001", "\0", "９",
        "AABBCC", "#fff", "#abcdef", "#000000", "1234567", "A#CDEF",
    ] {
        for field in [Field::Port, Field::Hex] {
            assert_eq!(field.draft(value), win(value, field, false) != u32::MAX);
            assert_eq!(
                field.value(value).unwrap_or(u32::MAX),
                win(value, field, true)
            );
        }
    }
    for bad in ["", "0", "65536", "99999", "-1", "+1", "000001", "\0", "９"] {
        assert_eq!(Field::Port.value(bad), None);
    }
    assert_eq!(Field::Port.value("65535"), Some(65535));
    assert_eq!(Field::Hex.value("#000000"), Some(0));
    assert_eq!(Field::Hex.value("abcdef"), Some(0xabcdef));
}
