//! Select entry points for the context supplied by the driver. Android can
//! return a newer context than the EGL configuration originally requested.
use std::ffi::CStr;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Api {
    Es2,
    Es3,
}

impl Api {
    pub(super) fn current(version: &CStr) -> Option<Self> {
        // Vendor suffixes can contain another version number.
        let token = version
            .to_str()
            .ok()?
            .strip_prefix("OpenGL ES ")?
            .split_ascii_whitespace()
            .next()?;
        let (major, minor) = token.split_once('.')?;
        minor.split('.').next()?.parse::<u32>().ok()?;
        match major {
            "2" => Some(Self::Es2),
            "3" => Some(Self::Es3),
            _ => None,
        }
    }

    pub(super) fn library(self) -> &'static CStr {
        match self {
            Self::Es2 => c"libGLESv2.so",
            Self::Es3 => c"libGLESv3.so",
        }
    }

    pub(super) fn allow(self, symbol: &CStr) -> bool {
        // Android may export ES3 names even with an ES2 context. Hiding
        // only these names allows glow to use OES_vertex_array_object.
        self == Self::Es3
            || !matches!(
                symbol.to_bytes(),
                b"glGenVertexArrays"
                    | b"glBindVertexArray"
                    | b"glDeleteVertexArrays"
                    | b"glIsVertexArray"
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn select_context_and_preserve_oes_fallback() {
        let v2 = Api::current(c"OpenGL ES 2.0 Vendor 3.2").unwrap();
        let v3 = Api::current(c"OpenGL ES 3.1 Mesa 20.2.0").unwrap();
        assert_eq!(v2.library(), c"libGLESv2.so");
        assert_eq!(v3.library(), c"libGLESv3.so");
        for symbol in [
            c"glBindVertexArray",
            c"glIsVertexArray",
            c"glGenVertexArrays",
            c"glDeleteVertexArrays",
        ] {
            assert!(!v2.allow(symbol));
            assert!(v3.allow(symbol));
        }
        for symbol in [
            c"glGetString",
            c"glGenVertexArraysOES",
            c"glDeleteVertexArraysOES",
        ] {
            assert!(v2.allow(symbol) && v3.allow(symbol));
        }
        assert_eq!(Api::current(c"OpenGL ES 3.0"), Some(Api::Es3));
        assert_eq!(Api::current(c"OpenGL ES 3.2.0 vendor"), Some(Api::Es3));
        for invalid in [
            c"",
            c"OpenGL ES-CM 1.1",
            c"OpenGL ES 2.",
            c"OpenGL ES x.y",
            c"OpenGL ES 3.2 \xFF",
        ] {
            assert_eq!(Api::current(invalid), None);
        }
    }
}
