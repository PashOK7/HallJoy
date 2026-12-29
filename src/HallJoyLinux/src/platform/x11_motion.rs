//! Native Xorg can deliver relative motion to a desktop client without
//! granting all processes read access to an evdev node. Only subscribe while
//! Mouse to Stick is enabled. Never collect keyboard, button or wheel edges.
use std::collections::BTreeSet;
use std::os::fd::AsRawFd;
use std::path::PathBuf;
use x11rb::{
    connection::Connection,
    protocol::{
        Event,
        xinput::{self as xi, ConnectionExt as _},
        xproto::{AtomEnum, ConnectionExt as _},
    },
    rust_connection::RustConnection,
};

const MAX_BATCH: usize = 256;

pub(super) struct Motion {
    connection: RustConnection,
    sources: BTreeSet<u16>,
    remainder: [i64; 2],
    pending: bool,
}

fn relative_pointer(device: &xi::XIDeviceInfo) -> bool {
    device.enabled && device.type_ == xi::DeviceType::SLAVE_POINTER
        && device.name != super::filter::MOUSE.as_bytes()
        && [0, 1].into_iter().all(|index| device.classes.iter().any(|class| {
            matches!(&class.data, xi::DeviceClassData::Valuator(v)
                if v.number == index && v.mode == xi::ValuatorMode::RELATIVE)
        }))
}

fn allowed_node(node: &[u8], denied: &[PathBuf]) -> bool {
    let path = node.strip_suffix(&[0]).unwrap_or(node);
    denied.iter().any(|p| p.as_os_str().as_encoded_bytes() == path)
}

impl Motion {
    pub(super) fn open(denied: &[PathBuf]) -> Option<Self> {
        if denied.is_empty() || crate::native_wayland()
            || std::env::var("XDG_SESSION_TYPE").is_ok_and(|s| s.eq_ignore_ascii_case("wayland"))
            || std::env::var_os("DISPLAY").is_none_or(|s| s.is_empty())
        {
            return None;
        }
        let (connection, screen) = x11rb::connect(None).ok()?;
        let root = connection.setup().roots.get(screen)?.root;
        let version = connection.xinput_xi_query_version(2, 1).ok()?.reply().ok()?;
        if (version.major_version, version.minor_version) < (2, 1) { return None; }
        let node = connection.intern_atom(true, b"Device Node").ok()?.reply().ok()?.atom;
        if node == x11rb::NONE { return None; }
        // Subscribe to hierarchy changes before enumeration so an ID reused
        // during hotplug can never silently take over an earlier source.
        connection.xinput_xi_select_events(root, &[
            xi::EventMask { deviceid: xi::Device::ALL.into(), mask: vec![xi::XIEventMask::HIERARCHY] },
            xi::EventMask { deviceid: xi::Device::ALL_MASTER.into(), mask: vec![xi::XIEventMask::RAW_MOTION] },
        ]).ok()?.check().ok()?;
        let devices = connection.xinput_xi_query_device(xi::Device::ALL).ok()?.reply().ok()?;
        let mut sources = BTreeSet::new();
        for device in devices.infos.iter().filter(|d| relative_pointer(d)) {
            let Ok(reply) = connection.xinput_xi_get_property(
                device.deviceid, false, node, AtomEnum::STRING.into(), 0, 64,
            ).ok()?.reply() else { continue };
            if reply.bytes_after == 0
                && reply.items.as_data8().is_some_and(|p| allowed_node(p, denied))
            {
                sources.insert(device.deviceid);
            }
        }
        if sources.is_empty() { return None; }
        Some(Self { connection, sources, remainder: [0; 2], pending: false })
    }

    pub(super) fn descriptor(&self) -> libc::pollfd {
        libc::pollfd { fd: self.connection.stream().as_raw_fd(), events: libc::POLLIN, revents: 0 }
    }

    pub(super) fn pending(&self) -> bool { self.pending }

    pub(super) fn read(&mut self, counts: &mut [i32; 2]) -> Result<(), ()> {
        self.pending = false;
        for _ in 0..MAX_BATCH {
            match self.connection.poll_for_event().map_err(|_| ())? {
                None => return Ok(()),
                // Keyboard-only changes (including a K4 descriptor switch)
                // must not interrupt an unrelated held mouse stick.
                Some(Event::XinputHierarchy(event)) if event.infos.iter().any(|info| {
                    u32::from(info.flags) != 0 && (self.sources.contains(&info.deviceid)
                        || info.type_ == xi::DeviceType::SLAVE_POINTER)
                }) => return Err(()),
                Some(Event::Error(_)) => return Err(()),
                Some(Event::XinputRawMotion(event)) if self.sources.contains(&event.sourceid) => {
                    accumulate(&event.valuator_mask, &event.axisvalues_raw, &mut self.remainder, counts);
                }
                _ => {}
            }
        }
        // Bytes can already be in x11rb's queue when the socket goes idle.
        self.pending = true;
        Ok(())
    }
}

fn accumulate(mask: &[u32], raw: &[xi::Fp3232], residual: &mut [i64; 2], counts: &mut [i32; 2]) {
    const ONE: i64 = 1 << 32;
    let Some(&bits) = mask.first() else { return };
    let mut values = raw.iter();
    for axis in 0..2 {
        if bits & (1 << axis) == 0 { continue; }
        let Some(v) = values.next() else { break };
        // XI2 packs only the set valuators. Preserve signed fractional counts
        // across packets, including small negative movements on a single axis.
        let fixed = (i64::from(v.integral) << 32) | i64::from(v.frac);
        let sum = residual[axis].saturating_add(fixed);
        residual[axis] = sum % ONE;
        counts[axis] = counts[axis].saturating_add((sum / ONE) as i32);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_permission_denied_devices_can_supply_motion() {
        let denied = [PathBuf::from("/dev/input/event2")];
        assert!(allowed_node(b"/dev/input/event2\0", &denied));
        assert!(allowed_node(b"/dev/input/event2", &denied));
        assert!(!allowed_node(b"/dev/input/event20", &denied));
        assert!(!allowed_node(b"/dev/input/event2\0other", &denied));
        assert!(!allowed_node(b"/dev/input/event2", &[]));
    }

    #[test]
    fn raw_motion_uses_sparse_signed_xy_and_preserves_partial_counts() {
        let mut counts = [0; 2];
        let mut residual = [0; 2];
        let fp = |integral, frac| xi::Fp3232 { integral, frac };
        for _ in 0..2 {
            accumulate(&[2], &[fp(-1, 1 << 31)], &mut residual, &mut counts);
            accumulate(&[5], &[fp(0, 1 << 31), fp(987, 0)], &mut residual, &mut counts);
        }
        assert_eq!(counts, [1, -1]);
        assert_eq!(residual, [0; 2]);
        accumulate(&[3], &[fp(-3, 0), fp(8, 0)], &mut residual, &mut counts);
        accumulate(&[4], &[fp(101, 0)], &mut residual, &mut counts);
        assert_eq!(counts, [-2, 7]);
    }
}
