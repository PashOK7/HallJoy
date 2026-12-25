//! Thread-bound filters for configured shortcuts and Block Bound controls.
//! No hook stores text or invokes a driver, file, channel or mixer.
use std::{
    cell::{RefCell,RefMut},
    io,ptr,rc::Rc,thread::LocalKey,
};
use windows_sys::Win32::{
    System::LibraryLoader::GetModuleHandleW, UI::WindowsAndMessaging::*,
};

pub(crate) fn own_foreground()->Option<bool> {
    let mut pid=0;
    unsafe {GetWindowThreadProcessId(GetForegroundWindow(), &mut pid);}
    // Never start suppressing physical keys on an unknown desktop.
    (pid != 0).then_some(pid == std::process::id())
}

pub(crate) type Slot<T>=RefCell<Option<Rc<RefCell<T>>>>;
pub(crate) trait Handler: Sized+'static {
    const KIND: WINDOWS_HOOK_ID;
    fn slot()-> &'static LocalKey<Slot<Self>>;
    /// # Safety
    /// The arguments must be the native action payload for KIND.
    unsafe fn suppress(&mut self, message:u32,data:isize)->bool;
}

pub(crate) fn with_handler<T:Handler>(f:impl FnOnce(&mut T)) -> bool {
    T::slot().try_with(|slot|{
        let Ok(current)=slot.try_borrow() else {return false;};
        let Some(t)=current.as_ref() else {return false;};
        let Ok(mut handler)=t.try_borrow_mut() else {return false;};
        f(&mut handler);
        true
    }).unwrap_or(false)
}

unsafe extern "system" fn dispatch<T: Handler>(code:i32,w:usize,l:isize)->isize {
    if code==HC_ACTION as i32 && l!=0 {
        let mut block=false;
        // SAFETY: dispatch is installed only for the type's own hook ID.
        with_handler::<T>(|h|block=unsafe{h.suppress(w as u32,l)});
        if block{return 1;}
    }
    unsafe{CallNextHookEx(ptr::null_mut(),code,w,l)}
}

/// Rc ensures that the owner pumps and removes its own hook.
pub(crate) struct Tap<T:Handler>{
    hook:HHOOK,
    data:Rc<RefCell<T>>,
}
impl<T:Handler> Tap<T>{
    pub(crate) fn install(initial:T) -> io::Result<Self> {
        if T::slot().with(|s|s.borrow().is_some()){
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        let data=Rc::new(RefCell::new(initial));
        let hook=unsafe{ SetWindowsHookExW(T::KIND,Some(dispatch::<T>),GetModuleHandleW(ptr::null()),0) };
        if hook.is_null(){return Err(io::Error::last_os_error());}
        T::slot().with(|s|s.replace(Some(data.clone())));
        Ok(Self{hook,data})
    }
    pub(crate) fn state(&self)->RefMut<'_,T>{self.data.borrow_mut()}
    pub(crate) fn enabled(&self)->bool{!self.hook.is_null()}
}
impl<T:Handler> Drop for Tap<T>{
    fn drop(&mut self){
        T::slot().with(|s|s.take());
        unsafe {UnhookWindowsHookEx(self.hook);}
    }
}
