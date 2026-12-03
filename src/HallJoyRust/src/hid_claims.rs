use std::{slice, sync::Mutex};

fn normalize(unit: u16) -> u16 {
    match unit {
        65..=90 => unit + 32, // SetupAPI path identifiers use ASCII case folding.
        47 => 92,             // Treat slash and backslash as the same separator.
        _ => unit,
    }
}

struct Claim {
    path: Vec<u16>,
    owner: u8,
}

#[derive(Default)]
struct Claims(Vec<Claim>);

impl Claims {
    fn index(&self, path: &[u16]) -> Option<usize> {
        self.0.iter().position(|claim| {
            claim.path.len() == path.len()
                && claim
                    .path
                    .iter()
                    .copied()
                    .eq(path.iter().copied().map(normalize))
        })
    }

    fn owner(&self, path: &[u16]) -> u8 {
        self.index(path).map_or(0, |index| self.0[index].owner)
    }

    fn claim(&mut self, path: &[u16], owner: u8) -> bool {
        if let Some(index) = self.index(path) {
            return self.0[index].owner == owner;
        }
        self.0.push(Claim {
            path: path.iter().copied().map(normalize).collect(),
            owner,
        });
        true
    }

    fn replace(&mut self, previous: &[u16], next: &[u16], owner: u8) -> bool {
        let Some(index) = self.index(previous) else {
            return false;
        };
        if self.0[index].owner != owner || self.index(next).is_some() {
            return false;
        }
        self.0[index].path = next.iter().copied().map(normalize).collect();
        true
    }

    fn release(&mut self, path: &[u16], owner: u8) -> bool {
        let Some(index) = self.index(path) else {
            return false;
        };
        if self.0[index].owner != owner {
            return false;
        }
        self.0.swap_remove(index);
        true
    }
}

static CLAIMS: Mutex<Claims> = Mutex::new(Claims(Vec::new()));

fn with_claims<T>(operation: impl FnOnce(&mut Claims) -> T) -> T {
    let mut claims = CLAIMS.lock().unwrap_or_else(|error| error.into_inner());
    operation(&mut claims)
}

unsafe fn utf16<'a>(path: *const u16, length: usize) -> Option<&'a [u16]> {
    if path.is_null() || !path.is_aligned() || length == 0 || length > isize::MAX as usize / 2 {
        return None;
    }
    // The Windows adapter borrows the complete path for this call.
    Some(unsafe { slice::from_raw_parts(path, length) })
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_hid_claims_reset_v1() {
    with_claims(|claims| claims.0.clear());
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_hid_claims_owner_v1(path: *const u16, length: usize) -> u8 {
    let Some(path) = (unsafe { utf16(path, length) }) else {
        return 0;
    };
    with_claims(|claims| claims.owner(path))
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_hid_claims_has_v1(owner: u8) -> bool {
    with_claims(|claims| claims.0.iter().any(|claim| claim.owner == owner))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_hid_claims_update_v1(
    operation: u32,
    owner: u8,
    path: *const u16,
    length: usize,
    next: *const u16,
    next_length: usize,
) -> bool {
    let Some(path) = (unsafe { utf16(path, length) }) else {
        return false;
    };
    if owner == 0 {
        return false;
    }
    match operation {
        1 => with_claims(|claims| claims.claim(path, owner)),
        2 => {
            let Some(next) = (unsafe { utf16(next, next_length) }) else {
                return false;
            };
            with_claims(|claims| claims.replace(path, next, owner))
        }
        3 => with_claims(|claims| claims.release(path, owner)),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_path_ownership_and_failed_replacement_preserve_sibling_claims() {
        let path = |value: &str| value.encode_utf16().collect::<Vec<_>>();
        let mut registry = Claims::default();
        let original = path(r"\\?\HID#ABC&COL01");
        let alias = path("//?/hid#abc&col01");
        let sibling = path(r"\\?\HID#ABC&COL02");
        let reconnected = path(r"\\?\HID#ABC&COL03");
        assert!(registry.claim(&original, 1));
        assert!(registry.claim(&alias, 1));
        assert!(!registry.claim(&alias, 2));
        assert!(registry.claim(&sibling, 2));
        assert!(!registry.replace(&alias, &sibling, 1));
        assert!(!registry.replace(&alias, &reconnected, 2));
        assert!(!registry.release(&alias, 2));
        assert_eq!(registry.owner(&original), 1);
        assert!(registry.replace(&alias, &reconnected, 1));
        assert_eq!(registry.owner(&original), 0);
        assert_eq!(registry.owner(&sibling), 2);
        assert_eq!(registry.owner(&reconnected), 1);
        assert!(registry.release(&reconnected, 1));
        assert_eq!(registry.owner(&reconnected), 0);
    }
}
