//! Android numeric device IDs are transient. Store a bounded identity made
//! from public port attributes. Ambiguous devices remain unselected.
pub fn identity(
    kind: i32,
    manufacturer: &str,
    product: &str,
    name: &str,
    port: i32,
) -> Option<String> {
    use std::fmt::Write as _;
    if kind <= 0 || port < 0 || (name.trim().is_empty() && product.trim().is_empty()) {
        return None;
    }
    let mut id = format!("{kind:08x}{port:08x}");
    for s in [manufacturer, product, name] {
        let term = s.trim();
        if id.len() + 2 + term.len() * 2 > 512 {
            return None;
        }
        write!(id, "{:02x}", term.len()).ok()?;
        for byte in term.as_bytes() {
            write!(id, "{byte:02x}").ok()?;
        }
    }
    Some(id)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn port_identity_does_not_depend_on_android_session_id() {
        let a = identity(1, "AB", "C", "Synth", 0).unwrap();
        assert_ne!(a, identity(1, "A", "BC", "Synth", 0).unwrap());
        assert_ne!(a, identity(1, "AB", "C", "Synth", 1).unwrap());
        assert!(a.len() <= 512 && a.bytes().all(|v| v.is_ascii_hexdigit()));
        assert!(identity(1, "", "", " ", 0).is_none());
        assert!(identity(1, "", "", "X".repeat(256).as_str(), 0).is_none());
    }
}
