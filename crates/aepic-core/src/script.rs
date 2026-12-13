//! Typed ExtendScript bridge: `AEGP_ExecuteScript` plus the memory-suite
//! helpers needed to read its result/error handles (Spike C, spec US2).
//!
//! `aepic-build` embeds a bundled ES3 script and generates Rust stubs in
//! `src/generated/scripts.rs`; those stubs call [`execute_script`] and
//! deserialize the returned JSON into `Result<T, ScriptError>`.

use aepic_sys::*;

use crate::ae::Ae;
use crate::error::{check_aerr, utf8_z, AeError, Result};

/// Failure of a script call, structured for AI/dev consumption (US4).
#[derive(Debug)]
pub struct ScriptError {
    /// `A_Err` from `AEGP_ExecuteScript` itself; `0` when the call
    /// succeeded but the script reported an error or bad payload.
    pub aegp_code: A_Err,
    /// Script-side error text when AE returned one.
    pub script_error: Option<String>,
    /// Transport-level failure description.
    pub message: String,
}

impl std::fmt::Display for ScriptError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)?;
        if let Some(e) = &self.script_error {
            write!(f, " (script: {e})")?;
        }
        Ok(())
    }
}

impl std::error::Error for ScriptError {}

/// Lock an `AEGP_MemHandle`, copy its bytes out as a Rust `Vec<u8>`, then
/// unlock and free the handle.
fn read_mem_handle(ae: &Ae, handle: AEGP_MemHandle) -> Result<Vec<u8>> {
    if handle.is_null() {
        return Ok(Vec::new());
    }
    let mem = ae.memory();
    let missing = || AeError::local("AEGP memory suite entry missing");
    let lock = mem.AEGP_LockMemHandle.ok_or_else(missing)?;
    let size_of = mem.AEGP_GetMemHandleSize.ok_or_else(missing)?;
    let unlock = mem.AEGP_UnlockMemHandle.ok_or_else(missing)?;
    let free = mem.AEGP_FreeMemHandle.ok_or_else(missing)?;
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
        let _ = free(handle);
        Ok(bytes)
    }
}

/// Execute `script` (UTF-8) inside AE's scripting engine.
///
/// Returns the script result string on success. When the script throws,
/// the error string AE captured is surfaced through [`ScriptError`].
/// `platform_encoding = true` selects UTF-8, matching what
/// `aepic-build` emits.
pub fn execute_script(ae: &Ae, script: &str) -> std::result::Result<Option<String>, ScriptError> {
    let script_z = utf8_z(script).map_err(|e| ScriptError {
        aegp_code: 0,
        script_error: None,
        message: e.to_string(),
    })?;
    let mut result_h: AEGP_MemHandle = std::ptr::null_mut();
    let mut error_h: AEGP_MemHandle = std::ptr::null_mut();
    let exec = ae.utility().AEGP_ExecuteScript.ok_or_else(|| ScriptError {
        aegp_code: 0,
        script_error: None,
        message: "AEGP_ExecuteScript missing from utility suite".to_string(),
    })?;
    let err = unsafe {
        exec(
            ae.plugin_id(),
            script_z.as_ptr(),
            1, // platform_encodingB: UTF-8
            &mut result_h,
            &mut error_h,
        )
    };
    let result_bytes = read_mem_handle(ae, result_h).map_err(|e| ScriptError {
        aegp_code: e.code,
        script_error: None,
        message: format!("reading script result: {e}"),
    })?;
    let error_bytes = read_mem_handle(ae, error_h).map_err(|e| ScriptError {
        aegp_code: e.code,
        script_error: None,
        message: format!("reading script error: {e}"),
    })?;
    let script_error = String::from_utf8(error_bytes)
        .ok()
        .map(|s| s.trim_end_matches('\0').to_string())
        .filter(|s| !s.is_empty());
    if err != 0 {
        return Err(ScriptError {
            aegp_code: err,
            script_error,
            message: format!("AEGP_ExecuteScript failed with A_Err {err}"),
        });
    }
    if let Some(e) = script_error {
        return Err(ScriptError {
            aegp_code: 0,
            script_error: Some(e.clone()),
            message: format!("script error: {e}"),
        });
    }
    let result = String::from_utf8(result_bytes).map_err(|e| ScriptError {
        aegp_code: 0,
        script_error: None,
        message: format!("script result is not UTF-8: {e}"),
    })?;
    let result = result.trim_end_matches('\0');
    Ok((!result.is_empty()).then(|| result.to_string()))
}

/// Borrowed context for generated script stubs: the live `Ae` handle
/// plus the plugin id `AEGP_ExecuteScript` needs.
pub struct ScriptContext<'a> {
    ae: &'a Ae,
}

impl<'a> ScriptContext<'a> {
    pub fn new(ae: &'a Ae) -> Self {
        ScriptContext { ae }
    }

    pub fn ae(&self) -> &Ae {
        self.ae
    }
}

/// Whether AE's scripting engine is available (scripting disabled builds
/// return false; callers can degrade gracefully).
pub fn scripting_available(ae: &Ae) -> Result<bool> {
    let mut available: A_Boolean = 0;
    let f = ae
        .utility()
        .AEGP_IsScriptingAvailable
        .ok_or_else(|| AeError::local("AEGP_IsScriptingAvailable missing"))?;
    unsafe { check_aerr("AEGP_IsScriptingAvailable", f(&mut available))? };
    Ok(available != 0)
}
