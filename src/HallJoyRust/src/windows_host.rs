use std::{ffi::c_void, ptr, slice};

type Handle = *mut c_void;
const SUCCESS: u32 = 0;
const ALREADY_EXISTS: u32 = 183;
const BUFFER_OVERFLOW: u32 = 111;
const INSUFFICIENT_BUFFER: u32 = 122;
const FILE_NOT_FOUND: i32 = 2;
const FILENAME_EXCED_RANGE: i32 = 206;
const VALUE_REG_SZ: u32 = 1;
const REQUIRE_REG_SZ: u32 = 2;
const TOKEN_QUERY: u32 = 8;
const TOKEN_USER: i32 = 1;
const KEY_SET_VALUE: u32 = 2;
const INVALID_WINDOW_HANDLE: u32 = 1400;
const RIDEV_REMOVE: u32 = 0x0001;
const RIDEV_INPUTSINK: u32 = 0x0100;

const ARGUMENT: &str = "--windows-startup";
const INSTANCE_PREFIX: &str = r"Global\HallJoy.InstanceGuard.v1.";

const fn wide<const N: usize>(text: &str) -> [u16; N] {
    assert!(text.len() + 1 == N);
    let mut result = [0; N];
    let mut index = 0;
    while index < text.len() {
        result[index] = text.as_bytes()[index] as u16;
        index += 1;
    }
    result
}

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const ENTRY: &str = "HallJoy";
const RUN_KEY: [u16; RUN.len() + 1] = wide(RUN);
const RUN_ENTRY: [u16; ENTRY.len() + 1] = wide(ENTRY);
const STARTUP_SUFFIX: &str = "\" --windows-startup";
const SUFFIX: [u16; STARTUP_SUFFIX.len() + 1] = wide(STARTUP_SUFFIX);

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateMutexW(attributes: *const c_void, initial_owner: i32, name: *const u16) -> Handle;
    fn CloseHandle(handle: Handle) -> i32;
    fn GetCurrentProcess() -> Handle;
    fn GetLastError() -> u32;
    fn SetLastError(error: u32);
    fn LocalFree(handle: Handle) -> Handle;
}

#[repr(C)]
struct RawInputDevice {
    usage_page: u16,
    usage: u16,
    flags: u32,
    target: Handle,
}

#[link(name = "user32")]
unsafe extern "system" {
    fn RegisterRawInputDevices(devices: *const RawInputDevice, count: u32, byte_size: u32) -> i32;
}

/// The app owns the process-wide mouse collection. Leave the live state alone
/// if the requested configuration is already applied or Windows rejected it.
#[unsafe(no_mangle)]
extern "C" fn halljoy_raw_mouse_subscription_v1(
    window: Handle,
    enabled: bool,
    subscribed: &mut bool,
) -> u32 {
    if enabled == *subscribed {
        return SUCCESS;
    }
    if enabled && window.is_null() {
        return INVALID_WINDOW_HANDLE;
    }
    let mouse = RawInputDevice {
        usage_page: 1,
        usage: 2,
        flags: if enabled {
            RIDEV_INPUTSINK
        } else {
            RIDEV_REMOVE
        },
        target: if enabled { window } else { ptr::null_mut() },
    };
    if unsafe { RegisterRawInputDevices(&mouse, 1, size_of::<RawInputDevice>() as u32) } == 0 {
        return unsafe { GetLastError() };
    }
    *subscribed = enabled;
    SUCCESS
}

#[repr(C)]
struct TokenUser {
    sid: Handle,
    attributes: u32,
}

#[link(name = "advapi32")]
unsafe extern "system" {
    fn OpenProcessToken(process: Handle, access: u32, token: *mut Handle) -> i32;
    fn GetTokenInformation(
        token: Handle,
        class: i32,
        buffer: *mut c_void,
        size: u32,
        required: *mut u32,
    ) -> i32;
    fn ConvertSidToStringSidW(sid: Handle, text: *mut *mut u16) -> i32;
    fn RegGetValueW(
        root: Handle,
        subkey: *const u16,
        name: *const u16,
        flags: u32,
        kind: *mut u32,
        data: *mut c_void,
        size: *mut u32,
    ) -> i32;
    fn RegCreateKeyExW(
        root: Handle,
        subkey: *const u16,
        reserved: u32,
        class: *const u16,
        options: u32,
        access: u32,
        attributes: *const c_void,
        key: *mut Handle,
        disposition: *mut u32,
    ) -> i32;
    fn RegDeleteKeyValueW(root: Handle, subkey: *const u16, name: *const u16) -> i32;
    fn RegSetValueExW(
        key: Handle,
        name: *const u16,
        reserved: u32,
        kind: u32,
        data: *const u8,
        size: u32,
    ) -> i32;
    fn RegCloseKey(key: Handle) -> i32;
}

unsafe extern "C" {
    fn _wcsicmp(left: *const u16, right: *const u16) -> i32;
}

#[unsafe(no_mangle)]
extern "C" fn halljoy_instance_name_v1(name: &mut [u16; 256]) -> u32 {
    let mut token: Handle = ptr::null_mut();
    let mut storage = [0usize; 512 / size_of::<usize>()];
    let mut required = 0;
    let mut sid_text = ptr::null_mut();
    unsafe {
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return GetLastError();
        }
        let read = GetTokenInformation(
            token,
            TOKEN_USER,
            storage.as_mut_ptr().cast(),
            512,
            &mut required,
        );
        let token_error = if read == 0 { GetLastError() } else { SUCCESS };
        CloseHandle(token);
        if read == 0 {
            return if token_error == INSUFFICIENT_BUFFER {
                BUFFER_OVERFLOW
            } else {
                token_error
            };
        }
        let user = &*storage.as_ptr().cast::<TokenUser>();
        if ConvertSidToStringSidW(user.sid, &mut sid_text) == 0 {
            return GetLastError();
        }
    }

    let prefix = INSTANCE_PREFIX.len();
    for (unit, byte) in name[..prefix].iter_mut().zip(INSTANCE_PREFIX.bytes()) {
        *unit = u16::from(byte);
    }
    let mut error = BUFFER_OVERFLOW;
    for (index, unit) in name[prefix..].iter_mut().enumerate() {
        // The SID conversion returns a Win32-owned NUL-terminated string.
        *unit = unsafe { *sid_text.add(index) };
        if *unit == 0 {
            error = SUCCESS;
            break;
        }
    }
    unsafe { LocalFree(sid_text.cast()) };
    error
}

#[unsafe(no_mangle)]
unsafe extern "C" fn halljoy_instance_acquire_v1(
    name: *const u16,
    handle: &mut Handle,
    error: &mut u32,
) -> u32 {
    *handle = ptr::null_mut();
    unsafe {
        SetLastError(SUCCESS);
        let mutex = CreateMutexW(ptr::null(), 0, name);
        let result = GetLastError();
        if mutex.is_null() {
            *error = result;
            return 2;
        }
        if result == ALREADY_EXISTS {
            CloseHandle(mutex);
            *error = result;
            return 1;
        }
        *handle = mutex;
        *error = SUCCESS;
        0
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn halljoy_instance_release_v1(handle: Handle) {
    if !handle.is_null() {
        unsafe { CloseHandle(handle) };
    }
}

fn startup_command(image: &[u16], output: &mut [u16; 261]) -> usize {
    if image.is_empty()
        || image.len() > 260 - ARGUMENT.len() - 3
        || image.contains(&u16::from(b'"'))
    {
        return 0;
    }
    output[0] = u16::from(b'"');
    output[1..1 + image.len()].copy_from_slice(image);
    let end = 1 + image.len() + SUFFIX.len();
    output[1 + image.len()..end].copy_from_slice(&SUFFIX);
    end - 1
}

#[unsafe(no_mangle)]
unsafe extern "C" fn halljoy_startup_command_v1(
    image: *const u16,
    length: usize,
    output: &mut [u16; 261],
) -> usize {
    if image.is_null() || length == 0 || length > 260 {
        return 0;
    }
    startup_command(unsafe { slice::from_raw_parts(image, length) }, output)
}

#[unsafe(no_mangle)]
unsafe extern "C" fn halljoy_startup_registered_v1(root: Handle, command: *const u16) -> bool {
    if command.is_null() || unsafe { *command } == 0 {
        return false;
    }
    let mut current = [0u16; 261];
    let mut size = size_of_val(&current) as u32;
    unsafe {
        RegGetValueW(
            root,
            RUN_KEY.as_ptr(),
            RUN_ENTRY.as_ptr(),
            REQUIRE_REG_SZ,
            ptr::null_mut(),
            current.as_mut_ptr().cast(),
            &mut size,
        ) == 0
            && _wcsicmp(current.as_ptr(), command) == 0
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn halljoy_startup_set_v1(
    root: Handle,
    command: *const u16,
    length: usize,
    enabled: bool,
) -> i32 {
    let Some(size) = length
        .checked_add(1)
        .and_then(|len| len.checked_mul(2))
        .and_then(|len| u32::try_from(len).ok())
    else {
        return FILENAME_EXCED_RANGE;
    };
    if command.is_null() || length == 0 {
        return FILENAME_EXCED_RANGE;
    }
    unsafe {
        if !enabled {
            if !halljoy_startup_registered_v1(root, command) {
                return 0;
            }
            return match RegDeleteKeyValueW(root, RUN_KEY.as_ptr(), RUN_ENTRY.as_ptr()) {
                FILE_NOT_FOUND => 0,
                error => error,
            };
        }

        let mut key: Handle = ptr::null_mut();
        let status = RegCreateKeyExW(
            root,
            RUN_KEY.as_ptr(),
            0,
            ptr::null(),
            0,
            KEY_SET_VALUE,
            ptr::null(),
            &mut key,
            ptr::null_mut(),
        );
        if status != 0 {
            return status;
        }
        let status = RegSetValueExW(
            key,
            RUN_ENTRY.as_ptr(),
            0,
            VALUE_REG_SZ,
            command.cast(),
            size,
        );
        RegCloseKey(key);
        status
    }
}

/// Keep the per-user instance guard compatible with previous Windows releases.
/// No handle or C calling convention escapes into the shared application.
pub struct Instance(Handle);

impl Instance {
    pub fn user_name() -> std::io::Result<String> {
        let mut name = [0; 256];
        let rc = halljoy_instance_name_v1(&mut name);
        if rc != SUCCESS { return Err(std::io::Error::from_raw_os_error(rc as _)); }
        let end = name.iter().position(|&ch| ch == 0).ok_or(std::io::ErrorKind::InvalidData)?;
        String::from_utf16(&name[..end]).map_err(|_| std::io::ErrorKind::InvalidData.into())
    }
    pub fn acquire() -> std::io::Result<Option<Self>> {
        let name: Vec<_> = Self::user_name()?.encode_utf16().chain([0]).collect();
        let mut handle = ptr::null_mut();
        let mut error = 0;
        // SAFETY: NUL-terminated name and caller-owned outputs, returned handle owned by Self.
        match unsafe { halljoy_instance_acquire_v1(name.as_ptr(), &mut handle, &mut error) } {
            0 => Ok(Some(Self(handle))),
            1 => Ok(None),
            _ => Err(std::io::Error::from_raw_os_error(error as _)),
        }
    }
}
impl Drop for Instance {
    fn drop(&mut self) {
        // SAFETY: the private handle is released exactly once.
        unsafe { halljoy_instance_release_v1(self.0) }
    }
}

/// With no request, inspect the current user's Run entry without modifying it.
pub fn login_setting(image: &std::path::Path, request: Option<bool>) -> std::io::Result<bool> {
    use std::os::windows::ffi::OsStrExt;
    let image: Vec<_> = image.as_os_str().encode_wide().collect();
    let mut command = [0; 261];
    let len = startup_command(&image, &mut command);
    if len == 0 || image.contains(&0) {
        return Err(std::io::Error::from_raw_os_error(FILENAME_EXCED_RANGE));
    }
    let user = 0x8000_0001u32 as i32 as isize as Handle;
    // SAFETY: predefined HKCU and command including the terminating NUL.
    unsafe {
        if let Some(enable) = request {
            let rc = halljoy_startup_set_v1(user, command.as_ptr(), len, enable);
            if rc != 0 { return Err(std::io::Error::from_raw_os_error(rc)); }
        }
        Ok(halljoy_startup_registered_v1(user, command.as_ptr()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn autorun_keeps_quotes_and_argument_with_the_documented_limit() {
        let mut output = [0u16; 261];
        let image: Vec<_> = r"W:\Hall Joy\HallJoy.exe".encode_utf16().collect();
        let len = startup_command(&image, &mut output);
        assert_eq!(
            String::from_utf16(&output[..len]).unwrap(),
            r#""W:\Hall Joy\HallJoy.exe" --windows-startup"#
        );
        assert_eq!(output[len], 0);
        let longest = 260 - ARGUMENT.len() - 3;
        let path = vec![b'x' as u16; longest + 1];
        assert_eq!(startup_command(&path[..longest], &mut output), 260);
        assert_eq!(startup_command(&path, &mut output), 0);
        assert_eq!(startup_command(&[b'"' as u16], &mut output), 0);
        assert_eq!(startup_command(&[], &mut output), 0);
    }
}
