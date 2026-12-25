//! Windows fatal exception adapter. Only allocate the two file names at
//! installation. Exception-time formatting and module lookup use stack space.
use super::Fault;
use crate::os::wide;
use std::{io, path::Path, ptr};
use windows_sys::Win32::{
    Foundation::{CloseHandle, GENERIC_WRITE, INVALID_HANDLE_VALUE},
    Storage::FileSystem::*,
    System::{
        Diagnostics::Debug::{
            EXCEPTION_EXECUTE_HANDLER, EXCEPTION_POINTERS, SetUnhandledExceptionFilter,
        },
        Memory::{MEM_IMAGE, MEMORY_BASIC_INFORMATION, VirtualQuery},
        ProcessStatus::K32GetMappedFileNameW,
        Threading::{GetCurrentProcess, GetCurrentThreadId},
    },
};

pub(super) struct Files {
    destination: Vec<u16>,
    staging: Vec<u16>,
}
impl Files {
    pub(super) fn new(root: &Path) -> io::Result<Self> {
        Ok(Self {
            destination: wide(root.join(super::NAME))?,
            staging: wide(root.join(format!(".crash-{}.tmp", std::process::id())))?,
        })
    }
    pub(super) fn save(&self, bytes: &[u8]) {
        // SAFETY: paths are precomputed, terminated and immutable. Never
        // truncate an existing or linked file. Only replace after flush.
        unsafe {
            let tmp = self.staging.as_ptr();
            let file = CreateFileW(
                tmp,
                GENERIC_WRITE,
                0,
                ptr::null(),
                CREATE_NEW,
                FILE_FLAG_WRITE_THROUGH | FILE_FLAG_OPEN_REPARSE_POINT,
                ptr::null_mut(),
            );
            if file == INVALID_HANDLE_VALUE {
                return;
            }
            let mut used = 0;
            let ready = WriteFile(
                file,
                bytes.as_ptr(),
                bytes.len() as u32,
                &mut used,
                ptr::null_mut(),
            ) != 0
                && used as usize == bytes.len()
                && FlushFileBuffers(file) != 0;
            CloseHandle(file);
            if !ready
                || MoveFileExW(
                    tmp,
                    self.destination.as_ptr(),
                    MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
                ) == 0
            {
                DeleteFileW(tmp);
            }
        }
    }
}

pub(super) fn thread_id() -> u32 {
    // SAFETY: current thread, no retained references.
    unsafe { GetCurrentThreadId() }
}
fn image_relative(pc: *const std::ffi::c_void, leaf: &mut [u8; 96]) -> Option<(&str, usize)> {
    if pc.is_null() {
        return None;
    }
    let mut image = MEMORY_BASIC_INFORMATION::default();
    let mut path = [0u16; 520];
    // SAFETY: only query the mapping. Never read from the fault address.
    // Avoid loading a module or asking for a loader lock in a dying process.
    let len = unsafe {
        if VirtualQuery(pc, &mut image, size_of::<MEMORY_BASIC_INFORMATION>()) == 0
            || image.Type != MEM_IMAGE
            || image.AllocationBase.is_null()
        {
            return None;
        }
        K32GetMappedFileNameW(
            GetCurrentProcess(),
            pc,
            path.as_mut_ptr(),
            path.len() as u32,
        )
    } as usize;
    if len == 0 || len >= path.len() {
        return None;
    }
    let basename = path[..len]
        .rsplit(|&u| u == b'\\' as u16 || u == b'/' as u16)
        .next()?;
    if basename.is_empty() || basename.len() > leaf.len() {
        return None;
    }
    for (out, &u) in leaf.iter_mut().zip(basename) {
        *out = u8::try_from(u).ok()?;
    }
    Some((
        std::str::from_utf8(&leaf[..basename.len()]).ok()?,
        (pc as usize).checked_sub(image.AllocationBase as usize)?,
    ))
}

unsafe extern "system" fn exception(info: *const EXCEPTION_POINTERS) -> i32 {
    // SAFETY: Windows supplies the record for this call only. Only use
    // the code and the exception PC, never the register/stack context.
    let record = unsafe { info.as_ref().and_then(|i| i.ExceptionRecord.as_ref()) };
    if let Some(record) = record {
        let mut bytes = [0; 96];
        let (module, offset) =
            image_relative(record.ExceptionAddress, &mut bytes).unwrap_or(("unknown", 0));
        super::report(Fault::Exception {
            code: record.ExceptionCode as u32,
            module,
            offset,
        });
    }
    EXCEPTION_EXECUTE_HANDLER
}

pub(super) fn install() {
    // SAFETY: process-lifetime callback in the main image.
    unsafe {
        SetUnhandledExceptionFilter(Some(exception));
    }
}

pub(super) fn verify(files: &Files, dest: &Path) -> io::Result<()> {
    let mut name = [0; 96];
    let (module, offset) = image_relative(exception as *const _, &mut name)
        .ok_or_else(|| io::Error::other("Missing executable mapping"))?;
    if module.contains(['/', '\\'])
        || offset == 0
        || image_relative(ptr::null(), &mut [0; 96]).is_some()
    {
        return Err(io::Error::other("Invalid exception module"));
    }
    let mut data = [0; 512];
    let body = super::encode(
        Fault::Exception {
            module: r"Q:\private\GDI32.dll",
            code: 0xC0000005,
            offset: 0x1234,
        },
        &mut data,
    )
    .ok_or(io::ErrorKind::InvalidData)?;
    files.save(body);
    let read = std::fs::read_to_string(dest)?;
    if read.as_bytes() != body
        || read.contains("private")
        || !read.contains("exception=0xC0000005\nfault=GDI32.dll+0x1234")
    {
        return Err(io::Error::other("Invalid exception report"));
    }
    Ok(())
}
