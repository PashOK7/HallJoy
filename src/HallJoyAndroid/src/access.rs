//! A support report is passive. Only include interfaces previously authorized
//! by the user. Never pop a USB permission dialog from a diagnostic request.
use std::io;
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(super) struct Access;
impl Access {
    pub(super) fn label(self) -> &'static str {
        "authorized"
    }
}
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(super) struct Interface {
    pub vid: u16,
    pub pid: u16,
    pub number: u16,
    pub access: Access,
    pub descriptor: bool,
}
pub(super) fn inventory() -> io::Result<Vec<Interface>> {
    let mut items = Vec::new();
    for device in crate::devices::current() {
        let (vid, pid) = device.layout.id;
        for i in &device.layout.interfaces {
            items.push(Interface {
                vid,
                pid,
                number: i.number as u16,
                access: Access,
                descriptor: device.descriptors.iter().any(|(n, _)| *n == i.number),
            });
        }
    }
    items.sort_unstable();
    Ok(items)
}
