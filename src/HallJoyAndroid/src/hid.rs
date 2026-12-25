//! Android USB host bridge. Revalidate device generation, active configuration
//! and report descriptor on the very connection used for I/O.
use super::hidraw::Feature;
use crate::{
    devices::{self, Attached},
    rongyuan::Report,
    usb_io::Pipe,
};
use std::{
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::Arc,
};
#[path = "digital.rs"]
mod digital;
pub(super) use digital::{DigitalDevice, DigitalScans, digital_keyboards, digital_keyboards_on};

#[derive(Clone)]
pub(super) struct Candidate {
    owner: Arc<Attached>,
    number: u8,
    descriptor: Arc<[u8]>,
}
impl Candidate {
    pub(super) fn same_collection(&self,other:&Self)->bool{self.number==other.number&&Arc::ptr_eq(&self.owner,&other.owner)}
    pub(super) fn exclusive_pair(&self) -> bool {
        self.owner.layout.interfaces.iter().any(|i| {
            i.number == self.number && matches!((i.input, i.output), (Some((_, 64)), Some((_, 64))))
        })
    }
    pub(super) fn open(
        &self,
        id: (u16, u16),
        writable: bool,
        accepts_descriptor: impl Fn(&[u8]) -> bool,
    ) -> io::Result<File> {
        self.owner.check()?;
        if self.owner.layout.id != id || !accepts_descriptor(&self.descriptor) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let reports =
            crate::descriptor::reports(&self.descriptor).ok_or(io::ErrorKind::InvalidData)?;
        if reports.has_desktop_input() {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        let input = reports
            .wire_reports()
            .filter_map(|(_, kind, n)| (kind == 0).then_some(n))
            .max()
            .unwrap_or(0);
        let (file, layout) = self.owner.handle.open()?;
        if layout != self.owner.layout {
            return Err(io::ErrorKind::NotConnected.into());
        }
        let pipe = Pipe::open(
            file,
            &layout,
            self.number,
            &self.descriptor,
            writable,
            input,
        )?;
        self.owner.check()?;
        super::diagnostics::verified_open(
            &self.owner.path().join(format!("if-{:02x}", self.number)),
            &self.descriptor,
        );
        Ok(File {
            owner: self.owner.clone(),
            pipe: Arc::new(pipe),
        })
    }
}
#[derive(Clone)]
pub(super) struct UsbInterface {
    pub node: Candidate,
    pub usb: PathBuf,
    pub id: (u16, u16),
}
impl UsbInterface {
    pub fn number(&self) -> Option<u16> {
        Some(self.node.number.into())
    }
    pub fn descriptor(&self) -> Option<&[u8]> {
        Some(&self.node.descriptor)
    }
}
pub(super) fn inventory() -> io::Result<Vec<UsbInterface>> {
    let mut list = vec![];
    for owner in devices::scan()? {
        for (number, descriptor) in &owner.descriptors {
            list.push(UsbInterface {
                node: Candidate {
                    owner: owner.clone(),
                    number: *number,
                    descriptor: descriptor.clone(),
                },
                usb: owner.path(),
                id: owner.layout.id,
            });
        }
    }
    Ok(list)
}
pub(super) fn attribute(path: impl AsRef<Path>) -> io::Result<String> {
    let path = path.as_ref();
    let owner = path
        .parent()
        .and_then(devices::by_path)
        .ok_or(io::ErrorKind::NotConnected)?;
    owner.check()?;
    match path.file_name().and_then(|n| n.to_str()) {
        Some("product") => Ok(owner.handle.name.clone()),
        Some("manufacturer") => Ok(owner.handle.maker.clone()),
        Some("serial") => owner.handle.serial(),
        _ => Err(io::ErrorKind::NotFound.into()),
    }
}
pub(super) fn hex(path: &Path) -> Option<u16> {
    let parent = path.parent()?;
    match path.file_name()?.to_str()? {
        "bInterfaceNumber" => {
            u16::from_str_radix(parent.file_name()?.to_str()?.strip_prefix("if-")?, 16).ok()
        }
        "idVendor" => Some(devices::by_path(parent)?.layout.id.0),
        "idProduct" => Some(devices::by_path(parent)?.layout.id.1),
        "bcdDevice" => Some(devices::by_path(parent)?.layout.revision),
        _ => None,
    }
}
pub(super) fn attachment(path: &Path) -> Option<u64> {
    let owner = devices::by_path(path)?;
    owner.check().ok()?;
    Some(owner.generation)
}
pub(super) fn xinput(path: &Path) -> bool {
    devices::by_path(path).is_some_and(|owner| owner.layout.xinput)
}
pub(super) struct File {
    owner: Arc<Attached>,
    pipe: Arc<Pipe>,
}
impl File {
    pub(super) fn try_clone(&self) -> io::Result<Self> {
        self.owner.check()?;
        Ok(Self {
            owner: self.owner.clone(),
            pipe: self.pipe.clone(),
        })
    }
}
impl Read for File {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.owner.check()?;
        if buf.is_empty() {
            return Ok(0);
        }
        self.pipe.read(buf)
    }
}
impl Write for File {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.owner.check()?;
        self.pipe.write(buf)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.owner.check()
    }
}
// Pipe::open already claims the USB interface until the last Arc is gone.
pub(super) fn lock_input(file:&File)->io::Result<()>{file.owner.check()}
pub(super) fn lock(file: &File) -> io::Result<()> {
    file.owner.check()?;
    file.pipe.lock()
}
pub(super) fn ready(file: &File, timeout: i32) -> io::Result<bool> {
    file.owner.check()?;
    file.pipe.ready(timeout)
}
pub(super) fn control_output(file: &File, report: &mut [u8]) -> io::Result<usize> {
    file.owner.check()?;
    file.pipe.set(2, report)
}
pub(super) fn feature(file: &File, op: Feature, report: &mut Report) -> io::Result<()> {
    file.owner.check()?;
    match op {
        Feature::Set => file.pipe.set(3, report).map(|_| ()),
        Feature::Get => file.pipe.get_feature(report),
    }
}
