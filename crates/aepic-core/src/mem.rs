//! `AEGP_MemorySuite1` helpers: UTF-16 conversion and mem-handle RAII.
//!
//! AE hands plugin code `AEGP_MemHandle`s for strings (item names, layer
//! names). Handles are freed with `AEGP_FreeMemHandle`; AE never frees them
//! on our behalf.

use aepic_sys::*;

use crate::ae::Ae;
use crate::error::{check_aerr, AeError, Result};

fn suite(ae: &Ae) -> &AEGP_MemorySuite1 {
    ae.memory()
}

/// Lock `handle`, copy its bytes out, and unlock. The caller still owns
/// `handle` and must free it.
pub(crate) fn read_mem_bytes(ae: &Ae, handle: AEGP_MemHandle) -> Result<Vec<u8>> {
    if handle.is_null() {
        return Ok(Vec::new());
    }
    let mem = suite(ae);
    let lock = mem
        .AEGP_LockMemHandle
        .ok_or_else(|| AeError::local("AEGP_LockMemHandle missing"))?;
    let unlock = mem
        .AEGP_UnlockMemHandle
        .ok_or_else(|| AeError::local("AEGP_UnlockMemHandle missing"))?;
    let size_of = mem
        .AEGP_GetMemHandleSize
        .ok_or_else(|| AeError::local("AEGP_GetMemHandleSize missing"))?;
    let mut ptr: *mut std::ffi::c_void = std::ptr::null_mut();
    let mut size: AEGP_MemSize = 0;
    unsafe {
        check_aerr("AEGP_LockMemHandle", lock(handle, &mut ptr))?;
        // Unlock on every path: an early `?` here would leave the handle
        // locked for its remaining lifetime.
        let result = (|| {
            check_aerr("AEGP_GetMemHandleSize", size_of(handle, &mut size))?;
            Ok(if ptr.is_null() || size == 0 {
                Vec::new()
            } else {
                std::slice::from_raw_parts(ptr.cast::<u8>(), size as usize).to_vec()
            })
        })();
        let _ = unlock(handle);
        result
    }
}

/// Decode an `AEGP_MemHandle` produced by a `*_name` getter as UTF-16.
pub(crate) fn read_utf16_handle(ae: &Ae, handle: AEGP_MemHandle) -> Result<String> {
    let bytes = read_mem_bytes(ae, handle)?;
    if bytes.len() % 2 != 0 {
        return Err(AeError::local("odd-length UTF-16 buffer"));
    }
    let units: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    Ok(String::from_utf16_lossy(&units)
        .trim_end_matches('\0')
        .to_string())
}

/// RAII guard that frees an `AEGP_MemHandle` on drop.
pub(crate) struct MemHandle {
    suite: *const AEGP_MemorySuite1,
    handle: AEGP_MemHandle,
}

impl MemHandle {
    /// Take ownership of a raw handle returned by an AEGP call.
    ///
    /// # Safety
    /// `handle` must have been produced by this plugin's AEGP calls and
    /// must not be freed elsewhere.
    pub(crate) unsafe fn new(ae: &Ae, handle: AEGP_MemHandle) -> Self {
        MemHandle {
            suite: ae.memory() as *const AEGP_MemorySuite1,
            handle,
        }
    }

    /// Decode the handle as UTF-16 (see [`read_utf16_handle`]).
    pub(crate) fn read_utf16(&self, ae: &Ae) -> Result<String> {
        // SAFETY: `self.suite` aliases the same table `ae` exposes; the
        // table outlives any in-flight AEGP call.
        read_utf16_handle(ae, self.handle)
    }
}

impl Drop for MemHandle {
    fn drop(&mut self) {
        if self.handle.is_null() {
            return;
        }
        unsafe {
            if let Some(free) = (*self.suite).AEGP_FreeMemHandle {
                let _ = free(self.handle);
            }
        }
    }
}

/// Owned NUL-terminated UTF-16 buffer for `*_nameZ` parameters.
///
/// A plain Rust allocation: AE only reads `*_nameZ` inputs for the
/// duration of the call, so no `AEGP_MemorySuite` round-trip is needed
/// (and an unlocked `AEGP_MemHandle` pointer must not be passed on).
pub(crate) struct Utf16Z {
    buf: Vec<A_UTF16Char>,
}

impl Utf16Z {
    /// Encode `text` as a NUL-terminated UTF-16 buffer.
    pub(crate) fn new(text: &str) -> Self {
        let mut buf: Vec<A_UTF16Char> = text.encode_utf16().collect();
        buf.push(0);
        Utf16Z { buf }
    }

    /// Borrow the NUL-terminated UTF-16 pointer. Valid while `self` lives.
    pub(crate) fn as_ptr(&self) -> *const A_UTF16Char {
        self.buf.as_ptr()
    }
}
