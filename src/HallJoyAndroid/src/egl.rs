//! Android owns ANativeWindow. Keep the GL context and texture cache across
//! surface recreation, detach synchronously before TerminateWindow returns.
use crate::gles::Api;
use android_activity::AndroidApp;
use egui_glow::{
    Painter,
    glow::{self, HasContext as _},
};
use std::{
    ffi::{CStr, c_char, c_void},
    io,
    ptr::{null, null_mut},
    sync::Arc,
};
type Handle = *mut c_void;
#[link(name = "EGL")]
unsafe extern "C" {
    fn eglGetDisplay(native: Handle) -> Handle;
    fn eglInitialize(display: Handle, major: *mut i32, minor: *mut i32) -> u32;
    fn eglChooseConfig(
        display: Handle,
        attributes: *const i32,
        config: *mut Handle,
        cap: i32,
        count: *mut i32,
    ) -> u32;
    fn eglGetConfigAttrib(display: Handle, config: Handle, key: i32, value: *mut i32) -> u32;
    fn eglCreateContext(
        display: Handle,
        config: Handle,
        shared: Handle,
        attributes: *const i32,
    ) -> Handle;
    fn eglCreatePbufferSurface(display: Handle, config: Handle, attributes: *const i32) -> Handle;
    fn eglCreateWindowSurface(
        display: Handle,
        config: Handle,
        window: Handle,
        attributes: *const i32,
    ) -> Handle;
    fn eglMakeCurrent(display: Handle, draw: Handle, read: Handle, context: Handle) -> u32;
    fn eglSwapBuffers(display: Handle, surface: Handle) -> u32;
    fn eglQuerySurface(display: Handle, surface: Handle, key: i32, value: *mut i32) -> u32;
    fn eglDestroySurface(display: Handle, surface: Handle) -> u32;
    fn eglDestroyContext(display: Handle, context: Handle) -> u32;
    fn eglGetProcAddress(symbol: *const c_char) -> *const c_void;
    fn eglGetError() -> i32;
    fn eglGetCurrentContext() -> Handle;
    fn eglTerminate(display: Handle) -> u32;
    fn eglReleaseThread() -> u32;
}
#[link(name = "GLESv2")]
unsafe extern "C" {
    fn glGetString(name: u32) -> *const c_char;
}
#[link(name = "android")]
unsafe extern "C" {
    fn ANativeWindow_setBuffersGeometry(
        window: Handle,
        width: i32,
        height: i32,
        format: i32,
    ) -> i32;
}
const NONE: i32 = 0x3038;
const WIDTH: i32 = 0x3057;
const HEIGHT: i32 = 0x3056;
const NATIVE_VISUAL: i32 = 0x302e;
const SURFACE_TYPE: i32 = 0x3033;
const RENDERABLE_TYPE: i32 = 0x3040;
const CLIENT_VERSION: i32 = 0x3098;
const RED: i32 = 0x3024;
const GREEN: i32 = 0x3023;
const BLUE: i32 = 0x3022;
const ALPHA: i32 = 0x3021;
fn check(success: bool, action: &'static str) -> io::Result<()> {
    if success {
        return Ok(());
    }
    // SAFETY: reads only the calling thread's EGL status.
    let code = unsafe { eglGetError() };
    let reason = format!("{action} EGL {code:04x}");
    crate::host::stage(&reason);
    Err(io::Error::other(reason))
}
pub(super) struct Surface {
    display: Handle,
    config: Handle,
    context: Handle,
    parking: Handle,
    window: Handle,
    library: Handle,
    painter: Option<Painter>,
    first_draw: bool,
}
impl Surface {
    pub fn new() -> io::Result<Self> {
        // Some Android displays expose only ES2, even when the host GPU
        // supports ES3. Keep the same egui painter and texture ownership.
        Self::with_version(3).or_else(|_| Self::with_version(2))
    }

    fn with_version(major: i32) -> io::Result<Self> {
        const WINDOW_AND_PBUFFER: i32 = 0x0004 | 0x0001;
        const ES3: i32 = 0x0040;
        const ES2: i32 = 0x0004;
        // SAFETY: the activity thread creates, uses and releases all handles.
        // Every partial initialization leaves its owned handles in Drop.
        unsafe {
            let display = eglGetDisplay(null_mut());
            check(
                !display.is_null() && eglInitialize(display, null_mut(), null_mut()) != 0,
                "initialize",
            )?;
            let mut s = Self {
                display,
                config: null_mut(),
                context: null_mut(),
                parking: null_mut(),
                window: null_mut(),
                library: null_mut(),
                painter: None,
                first_draw: true,
            };
            let attributes = [
                SURFACE_TYPE,
                WINDOW_AND_PBUFFER,
                RENDERABLE_TYPE,
                if major == 3 { ES3 } else { ES2 },
                RED,
                8,
                GREEN,
                8,
                BLUE,
                8,
                ALPHA,
                8,
                NONE,
            ];
            let mut count = 0;
            check(
                eglChooseConfig(display, attributes.as_ptr(), &mut s.config, 1, &mut count) != 0,
                "choose config",
            )?;
            if count != 1 || s.config.is_null() {
                crate::host::stage(&format!("no RGBA8 surface for ES{major}"));
                return Err(io::ErrorKind::Unsupported.into());
            }
            s.context = eglCreateContext(
                display,
                s.config,
                null_mut(),
                [CLIENT_VERSION, major, NONE].as_ptr(),
            );
            check(!s.context.is_null(), "context")?;
            s.parking =
                eglCreatePbufferSurface(display, s.config, [WIDTH, 1, HEIGHT, 1, NONE].as_ptr());
            check(
                !s.parking.is_null()
                    && eglMakeCurrent(display, s.parking, s.parking, s.context) != 0,
                "offscreen",
            )?;
            // The context is current on this thread. The version string
            // belongs to the driver and stays valid during this lookup.
            let version = glGetString(glow::VERSION);
            if version.is_null() {
                return Err(io::Error::other("no current GL version"));
            }
            let api = Api::current(CStr::from_ptr(version)).ok_or_else(|| {
                crate::host::stage("unsupported OpenGL ES version");
                io::ErrorKind::Unsupported
            })?;
            s.library = libc::dlopen(api.library().as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL);
            if s.library.is_null() {
                crate::host::stage("OpenGL ES library unavailable");
                return Err(io::ErrorKind::Unsupported.into());
            }
            let gl = glow::Context::from_loader_function_cstr(|c| {
                if !api.allow(c) {
                    return null();
                }
                let p = libc::dlsym(s.library, c.as_ptr());
                if !p.is_null() {
                    p.cast_const()
                } else {
                    eglGetProcAddress(c.as_ptr())
                }
            });
            let actual = gl.version().major;
            // egui_glow draws meshes with UNSIGNED_INT element indices.
            if actual < 3
                && !gl.supported_extensions().iter().any(|ext| {
                    matches!(
                        ext.as_str(),
                        "GL_OES_element_index_uint" | "OES_element_index_uint"
                    )
                })
            {
                crate::host::stage("ES2 lacks 32-bit mesh indices");
                return Err(io::ErrorKind::Unsupported.into());
            }
            s.painter = Some(Painter::new(Arc::new(gl), "", None, false).map_err(|e| {
                crate::host::stage("shader setup failed");
                io::Error::other(e.to_string())
            })?);
            crate::desktop::blur::gl::warmup(s.painter.as_ref().unwrap().gl());
            crate::host::stage(&format!("renderer ES{actual} requested ES{major}"));
            Ok(s)
        }
    }
    pub fn attach(&mut self, app: &AndroidApp) -> io::Result<()> {
        self.detach()?;
        let native = app.native_window().ok_or(io::ErrorKind::NotConnected)?;
        let ptr = native.ptr().as_ptr().cast();
        let mut visual = 0;
        // SAFETY: ANativeWindow is borrowed for these synchronous calls.
        // eglCreateWindowSurface retains the window until eglDestroySurface.
        unsafe {
            check(
                eglGetConfigAttrib(self.display, self.config, NATIVE_VISUAL, &mut visual) != 0,
                "visual",
            )?;
            if ANativeWindow_setBuffersGeometry(ptr, 0, 0, visual) < 0 {
                crate::host::stage("unsupported window pixel format");
                return Err(io::Error::other("unsupported window pixel format"));
            }
            self.window = eglCreateWindowSurface(self.display, self.config, ptr, null());
            check(
                !self.window.is_null()
                    && eglMakeCurrent(self.display, self.window, self.window, self.context) != 0,
                "window",
            )?;
        }
        Ok(())
    }
    pub fn detach(&mut self) -> io::Result<()> {
        if self.window.is_null() {
            return Ok(());
        }
        // SAFETY: no other thread can hold a current binding to this context.
        unsafe {
            let parked = eglMakeCurrent(self.display, self.parking, self.parking, self.context);
            let released = eglDestroySurface(
                self.display,
                std::mem::replace(&mut self.window, null_mut()),
            );
            check(parked != 0 && released != 0, "detach")
        }
    }
    pub fn attached(&self) -> bool {
        !self.window.is_null()
    }
    pub fn size(&self) -> Option<[u32; 2]> {
        if self.window.is_null() {
            return None;
        }
        let (mut width, mut height) = (0, 0);
        // SAFETY: the EGL surface and both output integers are live here.
        unsafe {
            if eglQuerySurface(self.display, self.window, WIDTH, &mut width) == 0
                || eglQuerySurface(self.display, self.window, HEIGHT, &mut height) == 0
            {
                return None;
            }
        }
        (width > 0 && height > 0).then_some([width as u32, height as u32])
    }
    pub fn present(
        &mut self,
        size: [u32; 2],
        pixels_per_point: f32,
        primitives: &[egui::ClippedPrimitive],
        textures: &egui::TexturesDelta,
    ) -> io::Result<()> {
        let painter = self.painter.as_mut().ok_or(io::ErrorKind::NotConnected)?;
        crate::desktop::blur::gl::trim(painter.gl());
        painter.clear(size, [0.103, 0.103, 0.103, 1.0]);
        painter.paint_and_update_textures(size, pixels_per_point, primitives, textures);
        // Check setup and the first draw once per context, without adding
        // a driver round trip to every subsequent frame.
        if std::mem::take(&mut self.first_draw) {
            // SAFETY: paint_and_update_textures just used this current context.
            let error = unsafe { painter.gl().get_error() };
            if error != glow::NO_ERROR {
                crate::host::stage(&format!("initial draw GL {error:04x}"));
            }
        }
        // SAFETY: the current thread owns a live window and context.
        check(
            unsafe { eglSwapBuffers(self.display, self.window) } != 0,
            "present",
        )
    }
}
impl Drop for Surface {
    fn drop(&mut self) {
        if let Some(mut painter) = self.painter.take() {
            // Detaching a lost surface can leave this thread without a
            // current context. In that case EGL frees the objects with it.
            // SAFETY: queries only the current thread's EGL binding.
            if unsafe { eglGetCurrentContext() } == self.context {
                crate::desktop::blur::gl::destroy(painter.gl());
                painter.destroy();
            }
        }
        // SAFETY: destroy only resources that finished initialization. No GL
        // wrapper or extension pointer survives the dlclose.
        unsafe {
            if !self.context.is_null() {
                eglMakeCurrent(self.display, null_mut(), null_mut(), null_mut());
            }
            for surface in [self.window, self.parking] {
                if !surface.is_null() {
                    eglDestroySurface(self.display, surface);
                }
            }
            if !self.context.is_null() {
                eglDestroyContext(self.display, self.context);
            }
            eglTerminate(self.display);
            eglReleaseThread();
            if !self.library.is_null() {
                libc::dlclose(self.library);
            }
        }
    }
}
