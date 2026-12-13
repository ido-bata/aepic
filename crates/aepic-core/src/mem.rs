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
        check_aerr("AEGP_GetMemHandleSize", size_of(handle, &mut size))?;
        let bytes = if ptr.is_null() || size == 0 {
            Vec::new()
        } else {
            std::slice::from_raw_parts(ptr.cast::<u8>(), size as usize).to_vec()
        };
        let _ = unlock(handle);
        Ok(bytes)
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
/// Keep the value alive for the duration of the AEGP call that consumes
/// the pointer.
pub(crate) struct Utf16Z {
    _mem: MemHandle,
    ptr: *const A_UTF16Char,
}

impl Utf16Z {
    /// Encode `text` as a NUL-terminated UTF-16 buffer in AE memory.
    pub(crate) fn new(ae: &Ae, text: &str) -> Result<Self> {
        let mut units: Vec<A_UTF16Char> = text.encode_utf16().collect();
        units.push(0);
        let mem = suite(ae);
        let new_mem = mem
            .AEGP_NewMemHandle
            .ok_or_else(|| AeError::local("AEGP_NewMemHandle missing"))?;
        let what = std::ffi::CString::new("aepic utf16").unwrap();
        let bytes = (units.len() * std::mem::size_of::<A_UTF16Char>()) as AEGP_MemSize;
        let mut handle: AEGP_MemHandle = std::ptr::null_mut();
        unsafe {
            check_aerr(
                "AEGP_NewMemHandle",
                new_mem(
                    ae.plugin_id(),
                    what.as_ptr(),
                    bytes,
                    AEGP_MemFlag_CLEAR as AEGP_MemFlag,
                    &mut handle,
                ),
            )?;
        }
        let guard = unsafe { MemHandle::new(ae, handle) };
        let mut ptr: *mut std::ffi::c_void = std::ptr::null_mut();
        unsafe {
            let lock = mem
                .AEGP_LockMemHandle
                .ok_or_else(|| AeError::local("AEGP_LockMemHandle missing"))?;
            check_aerr("AEGP_LockMemHandle", lock(guard.handle, &mut ptr))?;
            std::ptr::copy_nonoverlapping(
                units.as_ptr().cast::<u8>(),
                ptr.cast::<u8>(),
                bytes as usize,
            );
            let unlock = mem
                .AEGP_UnlockMemHandle
                .ok_or_else(|| AeError::local("AEGP_UnlockMemHandle missing"))?;
            let _ = unlock(guard.handle);
        }
        Ok(Utf16Z {
            _mem: guard,
            ptr: ptr as *const A_UTF16Char,
        })
    }

    /// Borrow the NUL-terminated UTF-16 pointer. Valid while `self` lives.
    pub(crate) fn as_ptr(&self) -> *const A_UTF16Char {
        self.ptr
    }
}
