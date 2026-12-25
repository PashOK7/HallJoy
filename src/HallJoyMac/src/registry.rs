//! I/O Registry enumeration without opening keyboard inputs. An attachment
//! uses the USB parent's registry ID. It cannot be reused by a replacement
//! on the same socket, even between two inventory scans.
use core_foundation::{
    base::{CFType, TCFType},
    data::CFData,
    number::CFNumber,
    string::CFString,
};
use std::{
    collections::BTreeMap,
    ffi::{c_char, c_void},
    io,
    path::{Path, PathBuf},
    ptr,
    sync::{Arc, Mutex, OnceLock},
};

#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    fn IOServiceMatching(class: *const c_char) -> *mut c_void;
    fn IOServiceGetMatchingServices(port: u32, spec: *mut c_void, iter: *mut u32) -> i32;
    fn IORegistryEntryIDMatching(id: u64) -> *mut c_void;
    fn IOServiceGetMatchingService(port: u32, spec: *mut c_void) -> u32;
    fn IORegistryEntryGetRegistryEntryID(object: u32, id: *mut u64) -> i32;
    fn IORegistryEntryGetParentEntry(object: u32, plane: *const c_char, parent: *mut u32) -> i32;
    fn IORegistryEntryCreateCFProperty(
        object: u32,
        key: *const c_void,
        alloc: *const c_void,
        options: u32,
    ) -> *const c_void;
    fn IOIteratorNext(iter: u32) -> u32;
    fn IOObjectRelease(object: u32) -> i32;
}

pub(super) struct Entry(pub(super) u32);
impl Drop for Entry {
    fn drop(&mut self) {
        // SAFETY: all Entry constructors consume a +1 IOKit object.
        unsafe {
            IOObjectRelease(self.0);
        }
    }
}

impl Entry {
    fn take(handle: u32) -> Option<Self> {
        (handle != 0).then(|| Self(handle))
    }

    pub(super) fn by_id(id: u64) -> Option<Self> {
        // SAFETY: matching service consumes the returned dictionary.
        unsafe {
            let matching = IORegistryEntryIDMatching(id);
            if matching.is_null() {
                return None;
            }
            Self::take(IOServiceGetMatchingService(0, matching))
        }
    }

    pub(super) fn id(&self) -> Option<u64> {
        let mut id = 0;
        // SAFETY: owned registry object and valid output buffer.
        (unsafe { IORegistryEntryGetRegistryEntryID(self.0, &mut id) } == 0 && id != 0)
            .then_some(id)
    }

    fn parent(&self) -> Option<Self> {
        let mut parent = 0;
        // SAFETY: the registry path is a NUL-terminated constant. On success
        // the parent reference is independently owned.
        if unsafe { IORegistryEntryGetParentEntry(self.0, c"IOService".as_ptr(), &mut parent) } != 0
        {
            return None;
        }
        Self::take(parent)
    }

    pub(super) fn property(&self, key: &str) -> Option<CFType> {
        let key = CFString::new(key);
        // SAFETY: the returned CFType has create ownership. Never downcast
        // registry data without checking the actual Core Foundation type.
        unsafe {
            let obj = IORegistryEntryCreateCFProperty(self.0, key.as_CFTypeRef(), ptr::null(), 0);
            (!obj.is_null()).then(|| CFType::wrap_under_create_rule(obj))
        }
    }

    fn number(&self, key: &str) -> Option<u16> {
        u16::try_from(self.property(key)?.downcast_into::<CFNumber>()?.to_i64()?).ok()
    }

    fn text(&self, key: &str) -> Option<String> {
        self.property(key)?
            .downcast_into::<CFString>()
            .map(|s| s.to_string())
    }

    fn usb_parent(&self) -> Option<(Entry, Option<u16>)> {
        let mut iface = self.number("bInterfaceNumber");
        let mut parent = self.parent()?;
        for _ in 0..24 {
            if iface.is_none() {
                iface = parent.number("bInterfaceNumber");
            }
            if parent.number("idVendor").is_some() && parent.number("idProduct").is_some() {
                return Some((parent, iface));
            }
            parent = parent.parent()?;
        }
        None
    }

    fn usb_id(&self) -> Option<(u16, u16)> {
        Some((self.number("idVendor")?, self.number("idProduct")?))
    }

    pub(super) fn metadata(&self) -> Option<UsbInterface> {
        let (parent, number) = self.usb_parent()?;
        let root = parent.id()?;
        let id = parent.usb_id()?;
        if self.number("VendorID").is_some_and(|v| v != id.0)
            || self.number("ProductID").is_some_and(|v| v != id.1)
        {
            return None;
        }
        let bytes = self
            .property("ReportDescriptor")?
            .downcast_into::<CFData>()?;
        if !(1..=16_384).contains(&bytes.bytes().len()) {
            return None;
        }
        Some(UsbInterface {
            node: Candidate {
                service: self.id()?,
                root,
                number,
                descriptor: Arc::from(bytes.bytes()),
            },
            id,
            usb: port(root),
        })
    }
}

fn port(id: u64) -> PathBuf {
    PathBuf::from(format!("usb-{id:016x}"))
}
fn root_id(path: &Path) -> Option<u64> {
    u64::from_str_radix(path.to_str()?.strip_prefix("usb-")?, 16).ok()
}

#[derive(Clone)]
pub(in crate::platform) struct Candidate {
    pub(super) service: u64,
    pub(super) root: u64,
    pub(super) number: Option<u16>,
    pub(super) descriptor: Arc<[u8]>,
}

impl Candidate {
    pub(in crate::platform) fn same_collection(&self,other:&Self)->bool{self.root==other.root&&self.service==other.service}
    pub(super) fn validate(&self, id: (u16, u16)) -> io::Result<Entry> {
        let entry = Entry::by_id(self.service).ok_or(io::ErrorKind::NotConnected)?;
        let current = entry.metadata().ok_or(io::ErrorKind::NotConnected)?;
        if current.id != id
            || current.node.root != self.root
            || current.node.number != self.number
            || current.node.descriptor != self.descriptor
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "USB HID identity changed",
            ));
        }
        Ok(entry)
    }

    #[cfg(feature = "desktop")]
    pub(super) fn diagnostic_node(&self) -> PathBuf {
        let mut key = port(self.root);
        if let Some(number) = self.number {
            key.push(format!("if-{number:02x}"));
        }
        key
    }
}

#[derive(Clone)]
pub(in crate::platform) struct UsbInterface {
    pub node: Candidate,
    pub usb: PathBuf,
    pub id: (u16, u16),
}

impl UsbInterface {
    pub fn number(&self) -> Option<u16> {
        self.node.number
    }
    pub fn descriptor(&self) -> Option<&[u8]> {
        Some(&self.node.descriptor)
    }
}

pub(in crate::platform) fn inventory() -> io::Result<Vec<UsbInterface>> {
    // Reuse immutable descriptor data for the lifetime of each registry ID.
    // Failed or incomplete entries are retried at the next scan.
    static CACHE: OnceLock<Mutex<BTreeMap<u64, UsbInterface>>> = OnceLock::new();
    let mut previous = CACHE
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let mut iter = 0;
    // SAFETY: consumes the dictionary on both success and failure.
    let ok = unsafe {
        let spec = IOServiceMatching(c"IOHIDDevice".as_ptr());
        !spec.is_null() && IOServiceGetMatchingServices(0, spec, &mut iter) == 0
    };
    if !ok || iter == 0 {
        return Err(io::Error::other("I/O Registry HID enumeration failed"));
    }
    let iter = Entry(iter);
    let mut next = BTreeMap::new();
    // SAFETY: the iterator is owned for the duration of this loop.
    while let Some(entry) = Entry::take(unsafe { IOIteratorNext(iter.0) }) {
        let Some(id) = entry.id() else { continue };
        if let Some(item) = previous.remove(&id).or_else(|| entry.metadata()) {
            next.insert(id, item);
        }
    }
    *previous = next;
    Ok(previous.values().cloned().collect())
}

pub(in crate::platform) fn attribute(path: impl AsRef<Path>) -> io::Result<String> {
    let path = path.as_ref();
    let root = path
        .parent()
        .and_then(root_id)
        .and_then(Entry::by_id)
        .ok_or(io::ErrorKind::NotConnected)?;
    match path.file_name().and_then(|n| n.to_str()) {
        Some("product") => root
            .text("USB Product Name")
            .or_else(|| root.text("Product")),
        Some("manufacturer") => root
            .text("USB Vendor Name")
            .or_else(|| root.text("Manufacturer")),
        Some("serial") => root
            .text("USB Serial Number")
            .or_else(|| root.text("SerialNumber")),
        _ => None,
    }
    .ok_or_else(|| io::ErrorKind::NotFound.into())
}

pub(in crate::platform) fn hex(path: &Path) -> Option<u16> {
    let parent = path.parent()?;
    match path.file_name()?.to_str()? {
        "bInterfaceNumber" => {
            u16::from_str_radix(parent.file_name()?.to_str()?.strip_prefix("if-")?, 16).ok()
        }
        key @ ("idVendor" | "idProduct" | "bcdDevice") => {
            Entry::by_id(root_id(parent)?)?.number(key)
        }
        _ => None,
    }
}

pub(in crate::platform) fn attachment(path: &Path) -> Option<u64> {
    let id = root_id(path)?;
    Entry::by_id(id)?.id().filter(|value| *value == id)
}

pub(in crate::platform) fn xinput(path: &Path) -> bool {
    let Some(usb) = root_id(path).and_then(Entry::by_id) else {
        return false;
    };
    let mut iter = 0;
    #[link(name = "IOKit", kind = "framework")]
    unsafe extern "C" {
        fn IORegistryEntryGetChildIterator(object: u32, plane: *const c_char, out: *mut u32)
        -> i32;
    }
    // SAFETY: all returned registry handles are owned until released by Entry.
    if unsafe { IORegistryEntryGetChildIterator(usb.0, c"IOService".as_ptr(), &mut iter) } != 0
        || iter == 0
    {
        return false;
    }
    let iter = Entry(iter);
    while let Some(child) = Entry::take(unsafe { IOIteratorNext(iter.0) }) {
        if child.number("bInterfaceNumber") == Some(0)
            && child.number("bInterfaceClass") == Some(255)
            && child.number("bInterfaceSubClass") == Some(0x5d)
            && child.number("bInterfaceProtocol") == Some(1)
        {
            return true;
        }
    }
    false
}
