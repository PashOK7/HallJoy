//! Record the HID interfaces verified during startup, not every HID node on
//! the machine. Publication is deferred until the first live depth frame.
//! No USB strings, device paths or report payloads are retained here.
use super::{Activity, Observation, TransportSession};
use std::cell::RefCell;

const LIMIT: usize = 4;
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct Interface {
    number: Option<u16>,
    usage: u32,
    bytes: [usize; 3],
}

thread_local! {
    static OPENING: RefCell<Option<Vec<Interface>>> = const { RefCell::new(None) };
}

pub(in crate::platform) struct Monitor {
    _scope: halljoy_mapping::report_rates::Scope,
    previous: Option<Vec<Interface>>,
}

impl Drop for Monitor {
    fn drop(&mut self) {
        OPENING.replace(self.previous.take());
    }
}

impl Observation {
    pub(in crate::platform) fn monitor(&self) -> Monitor {
        Monitor {
            _scope: self.activity.transport.enter(),
            previous: OPENING.replace(Some(Vec::new())),
        }
    }

    pub(super) fn publish_interfaces(&self) {
        if let Some(session) = TransportSession::current()
            && std::sync::Arc::ptr_eq(&session, &self.activity.transport)
            && let Some(entries) = OPENING.take()
        {
            let _ = self.activity.interfaces.set(entries);
        }
    }
}

pub(in crate::platform) fn verified_open(node: &std::path::Path, descriptor: &[u8]) {
    OPENING.with_borrow_mut(|entries| {
        let Some(entries) = entries.as_mut() else {
            return;
        };
        let Some(reports) = crate::descriptor::reports(descriptor) else {
            return;
        };
        let number = node
            .ancestors()
            .find_map(|p| super::hidraw::hex(&p.join("bInterfaceNumber")));
        for (usage, field, size) in reports.wire_reports() {
            if let Some(item) = entries
                .iter_mut()
                .find(|e| e.number == number && e.usage == usage)
            {
                item.bytes[field] = item.bytes[field].max(size);
            } else if entries.len() < LIMIT {
                let mut bytes = [0; 3];
                bytes[field] = size;
                entries.push(Interface {
                    number,
                    usage,
                    bytes,
                });
            }
        }
    });
}

impl Activity {
    pub(super) fn wooting_scale(&self, (vid, pid): (u16, u16)) -> Option<u32> {
        self.interfaces.get()?.iter().filter_map(|info|
            halljoy_mapping::wooting::full_scale(vid, pid, (info.usage >> 16) as u16)
        ).max()
    }

    pub(super) fn append_hid(&self, out: &mut String) {
        use std::fmt::Write;
        for info in self.interfaces.get().into_iter().flatten() {
            let [input, output, feature] = info.bytes;
            if let Some(n) = info.number {
                let _ = write!(out, " | MI_{n:02X}");
            }
            let _ = write!(
                out,
                " | HID {:04X}:{:04X} IN/OUT/F {input}/{output}/{feature} B",
                info.usage >> 16,
                info.usage & 0xffff
            );
        }
    }

    pub(super) fn hid_log(
        &self,
        time: u128,
        id: (u16, u16),
        generation: u64,
        protocol: &str,
        emit: &mut impl FnMut(&[u8]),
    ) {
        let (vid, pid) = id;
        for info in self.interfaces.get().into_iter().flatten() {
            let [input, output, feature] = info.bytes;
            let number = info
                .number
                .map_or_else(|| "--".into(), |v| format!("{v:02X}"));
            emit(format!(
                "uptime_ms={time} input.interface protocol={protocol:?} vid={vid:04X} pid={pid:04X} generation={generation} interface={number} usage={:04X}:{:04X} max_in_bytes={input} max_out_bytes={output} max_feature_bytes={feature}\n",
                info.usage >> 16, info.usage & 0xffff
            ).as_bytes());
        }
    }
}

#[test]
fn report_metadata_requires_a_matching_scope_and_omits_split_ids() {
    let path = std::path::Path::new("/sys/halljoy-fixture-absent");
    let group = super::RouteId::A0 as usize;
    let a = Observation::open(group, "test A", path);
    let b = Observation::open(group, "test B", path);
    let _a = a.monitor();
    // ID 4 carries 8 bytes plus the ID, ID 5 carries two.
    let descriptor = [
        6, 0x60, 0xff, 9, 0x61, 0xa1, 1, 0x75, 8, 0x95, 8, 0x85, 4, 9, 0x61, 0x81, 2, 0x95, 2,
        0x85, 5, 9, 0x61, 0x81, 2, 9, 0x61, 0xb1, 2, 0xc0,
    ];
    verified_open(path, &descriptor);
    verified_open(path, &descriptor);
    b.publish_interfaces();
    assert!(b.activity.interfaces.get().is_none());
    {
        let _b = b.monitor();
        let other = [&descriptor[..], &descriptor[..]].concat();
        verified_open(path, &other);
        b.publish_interfaces();
    }
    assert!(b.activity.interfaces.get().unwrap().is_empty());
    a.publish_interfaces();
    let mut details = String::new();
    a.activity.append_hid(&mut details);
    assert_eq!(details, " | HID FF60:0061 IN/OUT/F 9/0/3 B");
    let mut log = Vec::new();
    a.activity
        .hid_log(42, (0x1234, 0xabcd), 1, "test A", &mut |line| {
            log.extend_from_slice(line)
        });
    assert_eq!(
        String::from_utf8(log).unwrap(),
        "uptime_ms=42 input.interface protocol=\"test A\" vid=1234 pid=ABCD generation=1 interface=-- usage=FF60:0061 max_in_bytes=9 max_out_bytes=0 max_feature_bytes=3\n"
    );
}
