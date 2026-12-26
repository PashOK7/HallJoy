//! Windows collection I/O. All protocol selection and decoding are shared.
#[path="caps.rs"]
mod caps;
#[path="registry.rs"]
mod registry;
#[path="digital.rs"]
mod digital;
#[path="restore.rs"]
mod restore;
pub(super) use restore::RestoreTarget;
pub(super) use registry::{Candidate,UsbInterface,attachment,attribute,hex,inventory,xinput};
#[cfg(feature = "desktop")]
pub(super) use digital::{ControlReader, PreviewReader};
pub(super) use digital::{DigitalDevice,DigitalScans,digital_keyboards,digital_keyboards_on};
use super::hidraw::Feature;
use crate::rongyuan::Report;
use halljoy_mapping::windows_hid_io::Request;
use std::{collections::BTreeMap,io::{self,Read,Write},path::PathBuf,
    sync::{Arc,LazyLock,Mutex,Weak}};

// HIDCLASS user-mode buffered controls, matching the Windows SDK hidclass.h.
const fn hid_ioctl(index:u32,method:u32)->u32{(0x0b<<16)|(index<<2)|method}
const SET_FEATURE:u32=hid_ioctl(100,1);
const GET_FEATURE:u32=hid_ioctl(100,2);
const SET_OUTPUT:u32=hid_ioctl(101,1);
const TIMEOUT_MS:u32=50;

struct Sender {
    io:Request,
    padded:Vec<u8>,
}
struct Collection {
    path:PathBuf,
    layout:Arc<caps::Layout>,
    read:Mutex<Option<Request>>,
    write:Mutex<Sender>,
}
pub(super) struct File(Arc<Collection>);
impl File {
    pub(super) fn try_clone(&self)->io::Result<Self>{ Ok(Self(self.0.clone())) }
}

impl Candidate {
    pub(super) fn open(&self,id:(u16,u16),write:bool,shape:impl FnOnce(&[u8])->bool)->io::Result<File>{
        self.connect(id,write,false,shape)
    }
    pub(super) fn open_control(&self,id:(u16,u16),shape:impl FnOnce(&[u8])->bool)->io::Result<File>{
        self.connect(id,true,true,shape)
    }
    fn connect(&self,id:(u16,u16),write:bool,exclusive:bool,shape:impl FnOnce(&[u8])->bool)->io::Result<File>{
        let handle=Arc::new(self.active(id,write,exclusive,shape)?);
        let [input,output,feature]=self.layout.sizes;
        let reader=if input>0{Some(Request::new(handle.clone(),input)?)}else{None};
        let writer=Sender{io:Request::new(handle,output.max(feature).max(1))?,padded:vec![0;output]};
        Ok(File(Arc::new(Collection{path:self.path.clone(),layout:self.layout.clone(),
            read:Mutex::new(reader),write:Mutex::new(writer)})))
    }
}

pub(super) fn lock(file:&File)->io::Result<()>{
    // One writer per collection, including during route hand-off. Do not seize
    // a sibling USB keyboard/mouse interface or otherwise suppress typing.
    static OWNERS:LazyLock<Mutex<BTreeMap<PathBuf,Weak<Collection>>>>=LazyLock::new(||Mutex::new(BTreeMap::new()));
    let mut owners=OWNERS.lock().map_err(|_|io::ErrorKind::Other)?;
    owners.retain(|_,owner|owner.strong_count()!=0);
    if let Some(other)=owners.get(&file.0.path).and_then(Weak::upgrade)
        && !Arc::ptr_eq(&other,&file.0) {return Err(io::ErrorKind::WouldBlock.into());}
    owners.insert(file.0.path.clone(),Arc::downgrade(&file.0));
    Ok(())
}

pub(super) fn ready(file:&File,timeout:i32)->io::Result<bool>{
    let mut slot=file.0.read.lock().map_err(|_|io::ErrorKind::Other)?;
    slot.as_mut().ok_or(io::ErrorKind::Unsupported)?.ready(timeout.max(0) as u32)
}
impl Read for File {
    fn read(&mut self,out:&mut [u8])->io::Result<usize>{
        let mut slot=self.0.read.lock().map_err(|_|io::ErrorKind::Other)?;
        let rx=slot.as_mut().ok_or(io::ErrorKind::Unsupported)?;
        if !rx.ready(0)?{return Err(io::ErrorKind::WouldBlock.into());}
        let bytes=self.0.layout.decode(rx.take()?)?;
        out.get_mut(..bytes.len()).ok_or(io::ErrorKind::InvalidData)?.copy_from_slice(bytes);
        Ok(bytes.len())
    }
}

fn send(file:&File,bytes:&[u8],control:bool)->io::Result<usize>{
    let size=file.0.layout.output_size(bytes)?;
    let mut tx=file.0.write.lock().map_err(|_|io::ErrorKind::Other)?;
    let Sender{io,padded}=&mut *tx;
    let wire=if bytes.len()==size{bytes}else{
        padded.fill(0);
        padded[..bytes.len()].copy_from_slice(bytes);
        &padded[..]
    };
    let n=io.transfer(control.then_some(SET_OUTPUT),wire,false,TIMEOUT_MS)?;
    if n!=size && !(control && n==0){return Err(io::ErrorKind::WriteZero.into());}
    Ok(bytes.len())
}
impl Write for File {
    fn write(&mut self,bytes:&[u8])->io::Result<usize>{send(self,bytes,false)}
    fn flush(&mut self)->io::Result<()>{Ok(())}
}
pub(super) fn control_output(file:&File,report:&mut [u8])->io::Result<usize>{send(file,report,true)}
pub(super) fn feature(file:&File,op:Feature,report:&mut Report)->io::Result<()>{
    if file.0.layout.sizes[2]!=report.len() || report[0]!=0{return Err(io::ErrorKind::InvalidInput.into());}
    let mut tx=file.0.write.lock().map_err(|_|io::ErrorKind::Other)?;
    match op{
        Feature::Set=>{tx.io.transfer(Some(SET_FEATURE),report,false,TIMEOUT_MS)?;}
        Feature::Get=>{
            let n=tx.io.transfer(Some(GET_FEATURE),report,true,TIMEOUT_MS)?;
            let data=tx.io.take()?;
            *report=*crate::rongyuan::receiver::complete_feature(n,data)?;
        }
    }
    Ok(())
}
