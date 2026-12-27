//! Native monitor geometry and system resource locations. No application
//! state, page construction or drawing belongs to this module.
use std::{io,path::{Path,PathBuf},ptr};
use halljoy_mapping::window_placement::Rect;
use windows_sys::Win32::{Foundation::RECT,Graphics::Gdi::*,Globalization::*,System::SystemInformation::GetWindowsDirectoryW,
    UI::{HiDpi::*,Shell::ShellExecuteW,WindowsAndMessaging::SW_SHOWNORMAL}};

pub(crate) fn preferred_language()->String{
    let mut name=[0u16;85];
    let bytes=unsafe{LCIDToLocaleName(GetUserDefaultUILanguage() as u32,name.as_mut_ptr(),name.len() as i32,0)};
    if bytes>1 {String::from_utf16_lossy(&name[..bytes as usize-1])}else{String::new()}
}
fn font_directory()->Option<PathBuf>{
    use std::os::windows::ffi::OsStringExt;
    let mut directory=[0u16;1024];
    let end=unsafe{GetWindowsDirectoryW(directory.as_mut_ptr(),directory.len() as u32)} as usize;
    if end==0||end>=directory.len(){return None;}
    Some(PathBuf::from(std::ffi::OsString::from_wide(&directory[..end])).join("Fonts"))
}
pub(crate) fn ui_fonts(bold:bool)->impl Iterator<Item=PathBuf>{
    let names=if bold{["segoeuib.ttf","arialbd.ttf"]}else{["segoeui.ttf","arial.ttf"]};
    font_directory().into_iter().flat_map(move|dir|names.map(|font|dir.join(font)))
}
pub(crate) fn font_files(names:&'static [&'static str])->impl Iterator<Item=PathBuf>{
    font_directory().into_iter().flat_map(move|dir|names.iter().map(move|name|dir.join(name)))
}
pub(crate) fn fallback_fonts(language:&str)->impl Iterator<Item=(PathBuf,u32)>{
    let names=match language{
        "ko"=>["malgun.ttf","gulim.ttc","batang.ttc"],
        "ja"=>["YuGothM.ttc","meiryo.ttc","msgothic.ttc"],
        _=>["msyh.ttc","simsun.ttc","simhei.ttf"],
    };
    font_directory().into_iter().flat_map(move|dir|names.map(|font|(dir.join(font),0)))
}
pub(crate) fn work_areas(_:i32)->Option<Vec<Rect>>{
    unsafe extern "system" fn add(handle:HMONITOR,_:HDC,_:*mut RECT,param:isize)->i32{
        let mut info=MONITORINFO{cbSize:size_of::<MONITORINFO>() as u32,..Default::default()};
        if unsafe{GetMonitorInfoW(handle,&mut info)}!=0{
            let a=info.rcWork;
            let r=Rect{x:a.left,y:a.top,w:a.right-a.left,h:a.bottom-a.top};
            // SAFETY: EnumDisplayMonitors is synchronous. The vector belongs
            // to this call and is only accessed during its callbacks.
            if r.w>0&&r.h>0{unsafe{(&mut *(param as *mut Vec<Rect>)).push(r);}}
        }
        1
    }
    let mut out=Vec::new();
    if unsafe{EnumDisplayMonitors(ptr::null_mut(),ptr::null(),Some(add),(&mut out as *mut Vec<Rect>) as isize)}==0{return None;}
    Some(out)
}
pub(crate) fn dpi(area:Rect)->Option<i32>{
    let r=RECT{left:area.x,top:area.y,right:area.x.checked_add(area.w)?,bottom:area.y.checked_add(area.h)?};
    let m=unsafe{MonitorFromRect(&r,MONITOR_DEFAULTTONEAREST)};
    let (mut x,mut y)=(0,0);
    if !m.is_null() && unsafe{GetDpiForMonitor(m,MDT_EFFECTIVE_DPI,&mut x,&mut y)}==0 && (48..=768).contains(&x){Some(x as i32)}else{None}
}
pub(crate) fn open_file(path:&Path)->io::Result<()>{
    if !path.exists(){return Err(io::ErrorKind::NotFound.into());}
    let path=super::wide(std::path::absolute(path)?)?;
    // Shell extensions may block; delegate activation to a fresh STA.
    std::thread::Builder::new().name("open document".into()).spawn(move||unsafe{
        use windows_sys::Win32::System::Com::*;
        let hr=CoInitializeEx(ptr::null(),COINIT_APARTMENTTHREADED as u32);
        ShellExecuteW(ptr::null_mut(),windows_sys::core::w!("open"),path.as_ptr(),ptr::null(),ptr::null(),SW_SHOWNORMAL);
        if hr>=0{CoUninitialize();}
    })?;
    Ok(())
}

pub(crate) fn random(bytes:&mut [u8])->io::Result<()>{
    use windows_sys::Win32::Security::Cryptography::{BCryptGenRandom,BCRYPT_USE_SYSTEM_PREFERRED_RNG};
    let len=bytes.len().try_into().map_err(|_|io::ErrorKind::InvalidInput)?;
    let status=unsafe{BCryptGenRandom(ptr::null_mut(),bytes.as_mut_ptr(),len,BCRYPT_USE_SYSTEM_PREFERRED_RNG)};
    if status<0{return Err(io::Error::other("System random source unavailable"));}
    Ok(())
}
