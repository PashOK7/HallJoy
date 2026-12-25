//! Devices whose command protocol needs both a physical identity and an
//! unnumbered vendor collection. Discovery and offline qualification use
//! this table, including the case-sensitive custom firmware identity.
use crate::{magcore87, open_air75};

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub struct Device {
    pub usb:(u16,u16),
    pub product:&'static str,
    pub layout:&'static str,
    pub interface:Option<u16>,
    pub usage:u32,
    pub bytes:usize,
    exact_case:bool,
}
impl Device{
    pub fn product_matches(self,usb:(u16,u16),name:&str)->bool{
        let name=name.trim_end_matches(['\r','\n']);
        self.usb==usb&&if self.exact_case{name==self.product}else{name.eq_ignore_ascii_case(self.product)}
    }
    pub fn matches_report(self,id:u8,bytes:usize)->bool{id==0&&bytes==self.bytes}
    pub fn matches(self,usb:(u16,u16),name:&str,interface:Option<u16>,usage:u32,input:(u8,usize),output:(u8,usize))->bool{
        self.product_matches(usb,name)&&self.interface.is_none_or(|i|interface==Some(i))
         &&usage==self.usage&&self.matches_report(input.0,input.1)&&self.matches_report(output.0,output.1)
    }
}
pub const HE80:Device=Device{
    usb:super::HE80_USB,product:"EPOMAKER HE80",layout:"EPOMAKER HE80 ANSI",
    interface:None,usage:0xff68_0061,bytes:64,exact_case:false,
};
pub const BK_X68:Device=Device{usb:super::BK_X68_USB,product:"BK-X68",layout:"Fire Phoenix BK-X68 ANSI",..HE80};
pub const MAGCORE87:Device=Device{
    usb:magcore87::USB, product:magcore87::PRODUCT,layout:"EPOMAKER Magcore 87 ANSI",
    usage:magcore87::COLLECTION,bytes:magcore87::PAYLOAD_BYTES,..HE80
};
pub const AIR75:Device=Device{
    usb:open_air75::USB,product:open_air75::PRODUCT,layout:"NuPhy Air75 HE ANSI",
    interface:Some(1),usage:open_air75::COLLECTION,bytes:open_air75::PACKET_BYTES,exact_case:true,
};
