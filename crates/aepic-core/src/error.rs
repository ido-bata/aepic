//! Error type for AEGP calls.

use aepic_sys::{A_Err, A_char};
use std::ffi::{CStr, CString};

/// A non-zero `A_Err` returned by an AEGP suite call, or a Rust-side
/// failure (panic containment, invalid state).
#[derive(Debug)]
pub struct AeError {
    /// Raw `A_Err` code when the failure came from AE; `0` for local errors.
    pub code: A_Err,
    pub message: String,
}

impl AeError {
    pub fn aegp(code: A_Err, what: &str) -> Self {
        AeError {
            code,
            message: format!("{what} failed with A_Err {code}"),
        }
    }

    pub fn local(message: impl Into<String>) -> Self {
        AeError {
            code: 0,
            message: message.into(),
        }
    }
}

impl std::fmt::Display for AeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for AeError {}

pub type Result<T> = std::result::Result<T, AeError>;

/// Convert a non-zero `A_Err` into `Err`, preserving the code.
#[inline]
pub(crate) unsafe fn check_aerr(what: &str, err: A_Err) -> Result<()> {
    if err != 0 {
        Err(AeError::aegp(err, what))
    } else {
        Ok(())
    }
}

/// UTF-8 string -> NUL-terminated `A_char` buffer for menu names / undo labels.
pub(crate) fn utf8_z(text: &str) -> Result<CString> {
    CString::new(text).map_err(|_| AeError::local(format!("string contains NUL: {text:?}")))
}

/// Read a NUL-terminated `A_char` buffer produced by AE (best effort).
#[allow(dead_code)]
pub(crate) unsafe fn cstr_from_aegp(ptr: *const A_char) -> Option<String> {
    if ptr.is_null() {
        return None;
    }
    CStr::from_ptr(ptr).to_str().ok().map(str::to_string)
}
