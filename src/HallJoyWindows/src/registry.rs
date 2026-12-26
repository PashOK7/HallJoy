//! Inventory by physical USB parent, including composite devices and two
//! identical keyboards. A VID/PID pair alone is never a physical identity.
use super::caps;
use crate::os::{device_id,interfaces};
use std::{collections::BTreeMap,fs,io,os::windows::{fs::OpenOptionsExt,io::AsRawHandle},
    path::{Path,PathBuf},sync::{Arc,LazyLock,Mutex}};
use windows_sys::Win32::{
    Devices::{DeviceAndDriverInstallation::*,HumanInterfaceDevice::*,Properties::*},
    Foundation::{DEVPROPKEY,GENERIC_READ,GENERIC_WRITE,HANDLE},
    Storage::FileSystem::{FILE_FLAG_OVERLAPPED,FILE_SHARE_READ,FILE_SHARE_WRITE},
};

type Id=(u16,u16);
#[derive(Clone)]
pub(in crate::platform) struct Candidate {
    pub(super) path:PathBuf,
    pub(super) root:u32,
    pub(super) number:Option<u16>,
    pub(super) layout:Arc<caps::Layout>,
    pub(super) node:u32,
    pub(super) arrival:u64,
    pub(super) revision:u16,
}
#[derive(Clone)]
pub(in crate::platform) struct UsbInterface {
    pub node:Candidate,
    pub usb:PathBuf,
    pub id:Id,
}
impl UsbInterface {
    pub fn number(&self)->Option<u16>{self.node.number}
    pub fn descriptor(&self)->Option<&[u8]>{Some(&self.node.layout.descriptor)}
}

fn property(dev:u32,key:&DEVPROPKEY,kind:u32,out:&mut [u8])->Option<usize>{
    let mut size=out.len() as u32;
    let mut actual=0;
    // SAFETY: the CM output is bounded in bytes; only a matching property
    // type and length is returned to the typed decoder.
    let result=unsafe{CM_Get_DevNode_PropertyW(dev,key,&mut actual,out.as_mut_ptr(),&mut size,0)};
    (result==CR_SUCCESS && actual==kind && size as usize<=out.len()).then_some(size as usize)
}
fn arrival(dev:u32)->Option<u64>{
    let mut bytes=[0u8;8];
    if property(dev,&DEVPKEY_Device_LastArrivalDate,DEVPROP_TYPE_FILETIME,&mut bytes)?!=8{return None;}
    Some(u64::from_le_bytes(bytes))
}

fn usb_parent(mut dev:u32)->Option<(u32,Option<u16>)>{
    let mut mi=None;
    for _ in 0..10{
        let id=device_id(dev)?.to_ascii_uppercase();
        let mut parts=id.split('\\');
        let bus=parts.next()?;
        let name=parts.next()?;
        if let Some(mi_field)=name.split('&').find_map(|v|v.strip_prefix("MI_")){
            let value=u16::from_str_radix(mi_field,16).ok()?;
            if mi.replace(value).is_some_and(|prev|prev!=value){return None;}
        }else if bus=="USB" && name.starts_with("VID_") && name.contains("&PID_"){
            return Some((dev,mi));
        }
        let mut next=0;
        if unsafe{CM_Get_Parent(&mut next,dev,0)}!=CR_SUCCESS || next==dev {return None;}
        dev=next;
    }
    None
}

pub(super) fn port(root:u32)->PathBuf{PathBuf::from(format!("win-usb-{root:08x}"))}
fn dev(path:&Path)->Option<u32>{u32::from_str_radix(path.to_str()?.strip_prefix("win-usb-")?,16).ok()}

pub(in crate::platform) fn attachment(path:&Path)->Option<u64>{
    let root=dev(path)?;
    arrival(root).or_else(||device_id(root).map(|_|u64::from(root)))
}

pub(in crate::platform) fn xinput(path:&Path)->bool{
    let Some(root)=dev(path) else {return false;};
    let mut child=0;
    if unsafe{CM_Get_Child(&mut child,root,0)}!=CR_SUCCESS{return false;}
    let mut buf=[0;2048];
    for _ in 0..64 {
        if let Some(size)=property(child,&DEVPKEY_Device_CompatibleIds,DEVPROP_TYPE_STRING_LIST,&mut buf) {
            let ids:Vec<_>=buf[..size].chunks_exact(2).map(|b|u16::from_le_bytes([b[0],b[1]])).collect();
            let xusb=ids.split(|&v|v==0).any(|id|String::from_utf16(id).is_ok_and(|v|
                v.eq_ignore_ascii_case(r"USB\Class_FF&SubClass_5D&Prot_01") ||
                v.eq_ignore_ascii_case(r"USB\MS_COMP_XUSB10")));
            let (mut flags,mut problem)=(0,0);
            if xusb && unsafe{CM_Get_DevNode_Status(&mut flags,&mut problem,child,0)}==CR_SUCCESS
                && flags&DN_STARTED!=0 && problem==0 {return true;}
        }
        let next=child;
        if unsafe{CM_Get_Sibling(&mut child,next,0)}!=CR_SUCCESS{break;}
    }
    false
}

pub(super) fn open(path:&Path,access:u32)->io::Result<fs::File>{
    fs::OpenOptions::new().access_mode(access).share_mode(FILE_SHARE_READ|FILE_SHARE_WRITE)
        .custom_flags(FILE_FLAG_OVERLAPPED).open(path)
}
pub(super) fn attributes(handle:HANDLE)->io::Result<(Id,u16)>{
    let mut id=HIDD_ATTRIBUTES{Size:size_of::<HIDD_ATTRIBUTES>() as u32,..Default::default()};
    if !unsafe{HidD_GetAttributes(handle,&mut id)}{return Err(io::Error::last_os_error());}
    Ok(((id.VendorID,id.ProductID),id.VersionNumber))
}

impl Candidate{
    pub(in crate::platform) fn same_collection(&self,other:&Self)->bool{self.path==other.path&&self.root==other.root}
    pub(super) fn active(&self,id:Id,write:bool,exclusive:bool,shape:impl FnOnce(&[u8])->bool)->io::Result<fs::File>{
        let access=GENERIC_READ | if write {GENERIC_WRITE}else{0};
        let file=if exclusive {
            let otiim = self.number == Some(1) && halljoy_mapping::nuphy::otiim_layout(id.0,id.1).is_some();
            if !write || !crate::descriptor::reports(&self.layout.descriptor).is_some_and(|r|r.dedicated_mhub_pair()){
                return Err(io::ErrorKind::Unsupported.into());
            }
            let claim=|share|fs::OpenOptions::new().access_mode(access).share_mode(share)
                .custom_flags(FILE_FLAG_OVERLAPPED).open(&self.path);
            // Keep our passive Otiim reader, but exclude any other writer.
            let first=claim(if otiim { FILE_SHARE_READ } else { 0 });
            use halljoy_mapping::vendor_hid::mhub;
            let writer=if id==mhub::NANO68_USB && first.as_ref().is_err_and(|e|e.raw_os_error()==Some(32)) {
                mhub::with_readers(claim(FILE_SHARE_READ),||open(&self.path,GENERIC_WRITE))
            }else{first};
            writer.map_err(|e| {
                if e.raw_os_error()==Some(32){io::Error::from(io::ErrorKind::WouldBlock)}else{e}
            })?
        }else{open(&self.path,access)?};
        let raw=file.as_raw_handle();
        if attributes(raw)?!=(id,self.revision) ||
            usb_parent(self.node)!=Some((self.root,self.number)) ||
            attachment(&port(self.root))!=Some(self.arrival) ||
            caps::read(raw)?!=*self.layout || !shape(&self.layout.descriptor){
            return Err(io::ErrorKind::NotConnected.into());
        }
        #[cfg(feature="desktop")]
        {
            let mut location=port(self.root);
            if let Some(index)=self.number{location.push(format!("if-{index:02x}"));}
            super::super::diagnostics::verified_open(&location,&self.layout.descriptor);
        }
        Ok(file)
    }
}

#[derive(Clone,Default)]
struct Label {
    id:Id,
    revision:u16,
    product:Option<String>,
    manufacturer:Option<String>,
    serial:Option<String>,
}

#[derive(Default)]
struct Cache{
    labels:BTreeMap<u32,Label>,
    nodes:BTreeMap<PathBuf,UsbInterface>,
}

// Serialize scans, including one requested during K4 re-enumeration.
// Metadata readers use the last complete snapshot while CM calls and
// string descriptors are outstanding. Actual opens revalidate arrival.
static SCAN: Mutex<()> = Mutex::new(());
static CACHE: LazyLock<Mutex<Arc<Cache>>> = LazyLock::new(|| Mutex::new(Arc::default()));

fn read_label(handle:HANDLE,reader:unsafe extern "system" fn(HANDLE,*mut core::ffi::c_void,u32)->bool)->Option<String>{
    let mut text=[0u16;256];
    if !unsafe{reader(handle,text.as_mut_ptr().cast(),size_of_val(&text) as u32)}{return None;}
    let end=text.iter().position(|&v|v==0)?;
    if end==0{return None;}
    String::from_utf16(&text[..end]).ok()
}

pub(in crate::platform) fn inventory()->io::Result<Vec<UsbInterface>>{
    let _scan = SCAN.lock().map_err(|_| io::ErrorKind::Other)?;
    let list=interfaces(&GUID_DEVINTERFACE_HID)?;
    let cache = CACHE.lock().map_err(|_| io::ErrorKind::Other)?.clone();
    let mut next=Cache::default();
    for (path,node) in list {
        let Some((root,number))=usb_parent(node) else {continue;};
        let usb=port(root);
        let Some(stamp)=attachment(&usb) else{continue;};
        if let Some(old)=cache.nodes.get(&path)
            && old.node.node==node && old.node.root==root && old.node.number==number
            && old.node.arrival==stamp && stamp!=u64::from(root)
            && let Some(label)=cache.labels.get(&root) {
            next.labels.entry(root).or_insert_with(||label.clone());
            next.nodes.insert(path,old.clone());
            continue;
        }
        let Ok(file)=open(&path,0) else{continue;};
        let handle=file.as_raw_handle();
        let Ok((id,revision))=attributes(handle) else{continue;};
        let Ok(layout)=caps::read(handle) else{continue;};
        let label=next.labels.entry(root).or_insert_with(||Label{id,revision,..Default::default()});
        if label.id!=id || label.revision!=revision {continue;}
        if label.product.is_none(){label.product=read_label(handle,HidD_GetProductString);}
        if label.manufacturer.is_none(){label.manufacturer=read_label(handle,HidD_GetManufacturerString);}
        // Serial suffix is required only by the custom K4 transport. It
        // never becomes a diagnostic string or a persisted device identity.
        if id==(crate::descriptor::VID,crate::descriptor::PID) && label.serial.is_none(){
            label.serial=read_label(handle,HidD_GetSerialNumberString);
        }
        let candidate=Candidate{path:path.clone(),node,root,number,arrival:stamp,revision,layout:Arc::new(layout)};
        next.nodes.insert(path,UsbInterface{node:candidate,usb,id});
    }
    let result = next.nodes.values().cloned().collect();
    *CACHE.lock().map_err(|_| io::ErrorKind::Other)? = Arc::new(next);
    Ok(result)
}

pub(super) fn existing(path:&Path)->io::Result<Vec<UsbInterface>>{
    Ok(CACHE.lock().map_err(|_|io::ErrorKind::Other)?.nodes.values()
        .filter(|d|d.usb==path).cloned().collect())
}
pub(in crate::platform) fn attribute(path:impl AsRef<Path>)->io::Result<String>{
    let path=path.as_ref();
    let root=path.parent().and_then(dev).ok_or(io::ErrorKind::InvalidInput)?;
    let cache=CACHE.lock().map_err(|_|io::ErrorKind::Other)?;
    let label=cache.labels.get(&root).ok_or(io::ErrorKind::NotConnected)?;
    match path.file_name().and_then(|v|v.to_str()){
        Some("product")=>label.product.clone(),
        Some("manufacturer")=>label.manufacturer.clone(),
        Some("serial")=>label.serial.clone(),
        _=>None,
    }.ok_or_else(||io::ErrorKind::NotFound.into())
}
pub(in crate::platform) fn hex(path:&Path)->Option<u16>{
    let field=path.file_name()?.to_str()?;
    if field=="bInterfaceNumber"{
        return u16::from_str_radix(path.parent()?.file_name()?.to_str()?.strip_prefix("if-")?,16).ok();
    }
    let cache=CACHE.lock().ok()?;
    let label=cache.labels.get(&dev(path.parent()?)?)?;
    match field{"idVendor"=>Some(label.id.0),"idProduct"=>Some(label.id.1),"bcdDevice"=>Some(label.revision),_=>None}
}
