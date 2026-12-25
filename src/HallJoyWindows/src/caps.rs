//! Normalize an OS-parsed top-level HID collection to the input of the
//! shared descriptor validator. Do not send requests to discover report IDs.
//! A Windows collection size includes a report byte even for ID zero.
use windows_sys::Win32::{Devices::HumanInterfaceDevice::*,Foundation::HANDLE};
use std::{collections::BTreeMap,io};

#[derive(Clone,Debug,PartialEq,Eq)]
pub(super) struct Layout {
    pub(super) descriptor:Vec<u8>,
    pub(super) sizes:[usize;3],
    input:BTreeMap<u8,usize>,
    output:BTreeMap<u8,usize>,
}
#[derive(Default)]
struct Fields {
    bits:usize,
    bytes:usize,
    mixed:bool,
}
impl Fields {
    fn add(&mut self,width:u16,count:u16){
        if width==8 {self.bytes+=usize::from(count);}
        else {self.mixed=true;}
        self.bits+=usize::from(count)*usize::from(width);
    }
}

impl Layout {
    pub(super) fn decode<'a>(&self, packet:&'a[u8])->io::Result<&'a[u8]>{
        let id=*packet.first().ok_or(io::ErrorKind::UnexpectedEof)?;
        let bytes=*self.input.get(&id).ok_or(io::ErrorKind::InvalidData)?;
        // Windows may pad shorter numbered reports up to the longest in the
        // collection. Never expose that padding as key travel.
        if packet.len()!=bytes && packet.len()!=self.sizes[0] {return Err(io::ErrorKind::InvalidData.into());}
        packet.get(usize::from(id==0)..bytes).ok_or_else(||io::ErrorKind::InvalidData.into())
    }
    pub(super) fn output_size(&self,bytes:&[u8])->io::Result<usize>{
        if bytes.first().and_then(|id|self.output.get(id))!=Some(&bytes.len()){return Err(io::ErrorKind::InvalidInput.into());}
        Ok(self.sizes[1])
    }
}

struct Data(PHIDP_PREPARSED_DATA);
impl Drop for Data {
    fn drop(&mut self){unsafe {HidD_FreePreparsedData(self.0);}}
}
fn invalid()->io::Error{io::ErrorKind::InvalidData.into()}

fn fields(data:&Data,kind:i32,mut values:u16,mut buttons:u16)->io::Result<BTreeMap<u8,Fields>>{
    let mut ids=BTreeMap::<u8,Fields>::new();
    if values>4096 || buttons>4096 {return Err(invalid());}
    if values!=0 {
        let mut caps=vec![HIDP_VALUE_CAPS::default();values as usize];
        // SAFETY: the count supplied to HidP matches the initialized slice.
        let status=unsafe{HidP_GetValueCaps(kind,caps.as_mut_ptr(),&mut values,data.0)};
        if status!=HIDP_STATUS_SUCCESS || values as usize>caps.len(){return Err(invalid());}
        for cap in &caps[..values as usize] {
            if cap.IsAlias {continue;}
            ids.entry(cap.ReportID).or_default().add(cap.BitSize,cap.ReportCount);
        }
    }
    if buttons!=0 {
        let mut caps=vec![HIDP_BUTTON_CAPS::default();buttons as usize];
        let status=unsafe{HidP_GetButtonCaps(kind,caps.as_mut_ptr(),&mut buttons,data.0)};
        if status!=HIDP_STATUS_SUCCESS || buttons as usize>caps.len(){return Err(invalid());}
        for cap in &caps[..buttons as usize] {
            if cap.IsAlias {continue;}
            // Button arrays need not be bitfields. The top-level length is
            // authoritative for single-report collections (including boot HID).
            ids.entry(cap.ReportID).or_default().add(1,cap.ReportCount);
        }
    }
    Ok(ids)
}

fn emit(out:&mut Vec<u8>,tag:u8,bits:usize,ids:BTreeMap<u8,Fields>)->io::Result<BTreeMap<u8,usize>> {
    let mut lengths=BTreeMap::new();
    if bits==0 && ids.is_empty(){return Ok(lengths);}
    if ids.is_empty() || bits==0 || bits>4096*8 || (ids.len()>1 && ids.contains_key(&0)) {return Err(invalid());}
    let single=ids.len()==1;
    for (id,f) in ids {
        // HidP exposes a maximum for the whole collection. Only use a
        // shorter report when its own fields establish the shorter length.
        let n=if single {bits} else { f.bits };
        if n==0 || n>bits || f.bytes*8>n {return Err(invalid());}
        lengths.insert(id,1+n.div_ceil(8));
        out.push(0xa4); // push report-local globals
        if id!=0 {out.extend([0x85,id]);}
        let mut item=|width:u8,count:usize,flags:u8|{
            if count==0 {return;}
            out.extend([0x75,width,0x96,count as u8,(count>>8) as u8,tag,flags]);
        };
        let bytes=if f.mixed {0}else{f.bytes};
        item(8,bytes,2);
        item(1,n-bytes*8,if f.mixed {2}else{1});
        out.push(0xb4);
    }
    Ok(lengths)
}

pub(super) fn read(handle:HANDLE)->io::Result<Layout>{
    let mut data=0;
    // SAFETY: caller retains the metadata or active handle for this call.
    if !unsafe{HidD_GetPreparsedData(handle,&mut data)}{return Err(io::Error::last_os_error());}
    let data=Data(data);
    let mut caps=HIDP_CAPS::default();
    if unsafe{HidP_GetCaps(data.0,&mut caps)}!=HIDP_STATUS_SUCCESS {return Err(invalid());}
    let sizes=[caps.InputReportByteLength,caps.OutputReportByteLength,caps.FeatureReportByteLength].map(usize::from);
    let mut descriptor=vec![0x06,caps.UsagePage as u8,(caps.UsagePage>>8) as u8,0x0a,caps.Usage as u8,(caps.Usage>>8) as u8,0xa1,1];
    let mut add=|kind:i32,tag,values,buttons|{
        let ids=fields(&data,kind,values,buttons)?;
        emit(&mut descriptor,tag,sizes[kind as usize].saturating_sub(1)*8,ids)
    };
    let input=add(HidP_Input,0x81,caps.NumberInputValueCaps,caps.NumberInputButtonCaps)?;
    let output=add(HidP_Output,0x91,caps.NumberOutputValueCaps,caps.NumberOutputButtonCaps)?;
    add(HidP_Feature,0xb1,caps.NumberFeatureValueCaps,caps.NumberFeatureButtonCaps)?;
    descriptor.push(0xc0);
    Ok(Layout{descriptor,sizes,input,output})
}

#[cfg(test)]
mod tests{
    use super::*;
    use crate::descriptor::{is_raw_collection,reports,InputReport};

    fn bytes(id:u8,count:u16)->(u8,Fields) {
        let mut f=Fields::default();f.add(8,count); (id,f)
    }
    #[test]
    fn keychron_unnumbered_reports_accept_exactly_32_bytes(){
        let mut data=vec![0x06,0x60,0xff,0x09,0x61,0xa1,1];
        let input=emit(&mut data,0x81,256,[bytes(0,32)].into()).unwrap();
        let output=emit(&mut data,0x91,256,[bytes(0,32)].into()).unwrap();
        data.push(0xc0);
        assert!(is_raw_collection(&data));
        let layout=Layout{descriptor:data,input,output,sizes:[33,33,0]};
        assert_eq!(layout.decode(&[0;33]).unwrap().len(),32);
        assert!(layout.decode(&[0;32]).is_err());
        assert!(layout.decode(&[1;33]).is_err());
        assert_eq!(layout.output_size(&[0;33]).unwrap(),33);
        assert!(layout.output_size(&[1;33]).is_err());
    }

    #[test]
    fn collection_keeps_distinct_numbered_reports_and_trims_only_padding(){
        let mut data=vec![0x06,0xff,0xff,0x09,1,0xa1,1];
        let input=emit(&mut data,0x81,63*8,[bytes(5,31),bytes(6,63)].into()).unwrap();
        data.push(0xc0);
        assert!(reports(&data).unwrap().has_input(0xffff0001,InputReport{id:5,bytes:32}));
        let layout=Layout{descriptor:data,input,output:BTreeMap::new(),sizes:[64,0,0]};
        assert_eq!(layout.decode(&[5;64]).unwrap(),&[5;32]);
        assert_eq!(layout.decode(&[6;64]).unwrap(),&[6;64]);
        assert!(layout.decode(&[5;30]).is_err());
        assert!(layout.decode(&[8;32]).is_err());
        assert!(emit(&mut Vec::new(),0x81,64,[bytes(1,3),bytes(0,8)].into()).is_err());
        assert!(emit(&mut Vec::new(),0x81,64,BTreeMap::new()).is_err());
    }
}
