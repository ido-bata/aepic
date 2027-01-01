//! Non-intrusive test boundary (feature `e2e`, excluded from release
//! builds).
//!
//! A plugin under test publishes two hooks here; the panel's file
//! protocol (`aepic-panel`, also `e2e`-gated) calls them:
//!
//! - [`set_state_provider`]: JSON state the test asserts on
//!   (`ui.state` command).
//! - [`register_invoker`]: named plugin operations the test drives
//!   (`plugin.invoke <name> <json>` command).
//!
//! Everything is main-thread, matching AE's plugin threading model.

use std::collections::HashMap;
use std::sync::Mutex;

use serde_json::Value;

pub mod host_binding;

/// Produces the JSON document `ui.state` returns to the harness.
pub type StateProvider = fn() -> Value;

/// Runs a `plugin.invoke` handler; args is the parsed JSON payload.
pub type Invoker = fn(&Value) -> Result<Value, String>;

static STATE_PROVIDER: Mutex<Option<StateProvider>> = Mutex::new(None);
static INVOKERS: Mutex<Option<HashMap<String, Invoker>>> = Mutex::new(None);

/// FNV-1a 64-bit fingerprint — the "build" half of the E2E ready-marker
/// identity. Not cryptographic; it only has to distinguish binaries.
/// `aepic test` computes the same value over the installed executable
/// and rejects ready markers from a different build.
pub fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf29ce484222325u64;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

/// Prefix for identity-scoped AE launch bindings.
pub const TRIGGER_ENV_PREFIX: &str = "AE_E2E_TRIGGER_V3_";

/// Scope AE's launch variable to the exact plugin ID and executable fingerprint.
/// Legacy panels read only the bare variable used by the Node runner.
pub fn trigger_env_key(id: &str, build: &str) -> String {
    use std::fmt::Write;
    let mut key = format!("{TRIGGER_ENV_PREFIX}{build}_");
    for byte in id.bytes() {
        write!(&mut key, "{byte:02x}").unwrap();
    }
    key
}

/// Maps a plugin identifier to the trigger file name `aepic test`
/// derives for it: ASCII alphanumerics, `.`, `_`, `-` pass through;
/// everything else becomes `_`. Shared by the CLI (which names the
/// channel) and the panel harness (which only binds a channel whose
/// file name matches its own id), so the two sides cannot drift.
pub fn sanitize_trigger_id(id: &str) -> String {
    id.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') {
                c
            } else {
                '_'
            }
        })
        .collect()
}

/// Registers the state document provider (last registration wins).
pub fn set_state_provider(provider: StateProvider) {
    if let Ok(mut slot) = STATE_PROVIDER.lock() {
        *slot = Some(provider);
    }
}

/// Registers a named `plugin.invoke` handler (last registration wins).
pub fn register_invoker(name: impl Into<String>, invoker: Invoker) {
    if let Ok(mut slot) = INVOKERS.lock() {
        slot.get_or_insert_with(HashMap::new)
            .insert(name.into(), invoker);
    }
}

/// The plugin's current state document, if a provider is registered.
pub fn state() -> Option<Value> {
    STATE_PROVIDER
        .lock()
        .ok()
        .and_then(|slot| slot.map(|f| f()))
}

/// Runs a registered invoker by name.
pub fn invoke(name: &str, args: &Value) -> Result<Value, String> {
    let invoker = INVOKERS
        .lock()
        .ok()
        .and_then(|slot| slot.as_ref().and_then(|m| m.get(name).copied()))
        .ok_or_else(|| format!("no invoker registered for `{name}`"))?;
    invoker(args)
}

/// `ui.state` payload: compact single-line JSON for the result file.
pub fn state_json() -> Option<String> {
    state().map(|v| serde_json::to_string(&v).unwrap_or_else(|_| "null".into()))
}

/// `plugin.invoke` entry point taking the raw JSON argument string from
/// the protocol line; a missing/invalid payload decodes as `null`.
pub fn invoke_json(name: &str, args_json: &str) -> Result<String, String> {
    let args: Value = serde_json::from_str(args_json).unwrap_or(Value::Null);
    invoke(name, &args).map(|v| serde_json::to_string(&v).unwrap_or_else(|_| "null".into()))
}

// ---------------------------------------------------------------------------
// Project-identity diagnostic probe (e2e builds only).
//
// Gathers the observable identity signals needed to evaluate the
// unsaved-project rebind residual: item-ID uniqueness scope,
// `AEGP_ProjectH` pointer stability, root-folder item IDs, and the
// untitled project name. Drives raw suites — only compiled with `e2e`.
// ---------------------------------------------------------------------------

use crate::ae::Ae;
use crate::error::{AeError, Result as CoreResult};
use aepic_sys::*;
use serde_json::{json, Value as JsonValue};

fn probe_missing(what: &str) -> AeError {
    AeError::local(format!("{what} missing"))
}

unsafe fn probe_check(what: &str, err: A_Err) -> CoreResult<()> {
    crate::error::check_aerr(what, err)
}

/// Reports whether AE has an active project item of any kind.
/// Call from an AEGP context where active-item queries are valid.
pub fn has_active_item(ae: &Ae) -> CoreResult<bool> {
    let mut item_h = std::ptr::null_mut();
    let active = ae
        .item()
        .AEGP_GetActiveItem
        .ok_or_else(|| probe_missing("AEGP_GetActiveItem"))?;
    unsafe { probe_check("AEGP_GetActiveItem", active(&mut item_h))? };
    Ok(!item_h.is_null())
}

fn project_snapshot_json(ae: &Ae, index: i32) -> CoreResult<JsonValue> {
    let mut h: AEGP_ProjectH = std::ptr::null_mut();
    let get = ae
        .proj()
        .AEGP_GetProjectByIndex
        .ok_or_else(|| probe_missing("AEGP_GetProjectByIndex"))?;
    unsafe { probe_check("AEGP_GetProjectByIndex", get(index, &mut h))? };
    if h.is_null() {
        return Ok(json!({ "index": index, "null": true }));
    }
    let path = crate::model::project::project_path(ae, h).unwrap_or_else(|e| format!("<err {e}>"));
    let name = unsafe {
        match ae.proj().AEGP_GetProjectName {
            Some(f) => {
                let mut buf = [0i8; 256];
                let e = f(h, buf.as_mut_ptr());
                if e == 0 {
                    buf[buf.len() - 1] = 0;
                    std::ffi::CStr::from_ptr(buf.as_ptr())
                        .to_string_lossy()
                        .into_owned()
                } else {
                    format!("<aerr {e}>")
                }
            }
            None => "<missing>".into(),
        }
    };
    let (root_ptr, root_id) = unsafe {
        match ae.proj().AEGP_GetProjectRootFolder {
            Some(f) => {
                let mut root: AEGP_ItemH = std::ptr::null_mut();
                let e = f(h, &mut root);
                if e != 0 || root.is_null() {
                    (format!("<aerr {e}>"), JsonValue::Null)
                } else {
                    let id = match ae.item().AEGP_GetItemID {
                        Some(g) => {
                            let mut id: A_long = -1;
                            let ie = g(root, &mut id);
                            if ie == 0 {
                                json!(id)
                            } else {
                                json!(format!("<aerr {ie}>"))
                            }
                        }
                        None => json!("<missing>"),
                    };
                    (format!("{root:p}"), id)
                }
            }
            None => ("<missing>".into(), JsonValue::Null),
        }
    };
    let mut items = Vec::new();
    let mut cur: AEGP_ItemH = std::ptr::null_mut();
    let first = ae
        .item()
        .AEGP_GetFirstProjItem
        .ok_or_else(|| probe_missing("AEGP_GetFirstProjItem"))?;
    unsafe { probe_check("AEGP_GetFirstProjItem", first(h, &mut cur))? };
    let mut n = 0;
    while !cur.is_null() && n < 50 {
        let (id, t) = unsafe {
            let id = match ae.item().AEGP_GetItemID {
                Some(g) => {
                    let mut id: A_long = -1;
                    let e = g(cur, &mut id);
                    if e == 0 {
                        json!(id)
                    } else {
                        json!(format!("err{e}"))
                    }
                }
                None => json!("?"),
            };
            let t = match ae.item().AEGP_GetItemType {
                Some(g) => {
                    let mut t: AEGP_ItemType = 0;
                    let e = g(cur, &mut t);
                    if e == 0 {
                        json!(t as i64)
                    } else {
                        json!(format!("err{e}"))
                    }
                }
                None => json!("?"),
            };
            (id, t)
        };
        items.push(json!({ "ptr": format!("{cur:p}"), "id": id, "type": t }));
        let mut next: AEGP_ItemH = std::ptr::null_mut();
        let f = ae
            .item()
            .AEGP_GetNextProjItem
            .ok_or_else(|| probe_missing("AEGP_GetNextProjItem"))?;
        unsafe { probe_check("AEGP_GetNextProjItem", f(h, cur, &mut next))? };
        cur = next;
        n += 1;
    }
    Ok(json!({
        "index": index,
        "proj_ptr": format!("{h:p}"),
        "path": path,
        "name": name,
        "root_ptr": root_ptr,
        "root_item_id": root_id,
        "items": items,
    }))
}

/// Snapshot every open project.
pub fn project_snapshot(ae: &Ae) -> CoreResult<JsonValue> {
    let mut count: i32 = 0;
    let f = ae
        .proj()
        .AEGP_GetNumProjects
        .ok_or_else(|| probe_missing("AEGP_GetNumProjects"))?;
    unsafe { probe_check("AEGP_GetNumProjects", f(&mut count))? };
    let mut projects = Vec::new();
    for i in 0..count {
        projects.push(project_snapshot_json(ae, i)?);
    }
    Ok(json!({ "num_projects": count, "projects": projects }))
}

/// Close the current project(s) unsaved via `AEGP_NewProject`, add a
/// marker comp to the fresh project, and return before/after snapshots.
pub fn project_switch_probe(ae: &Ae) -> CoreResult<JsonValue> {
    let before = project_snapshot(ae)?;
    crate::script::execute_script(
        ae,
        "try { app.project.items.addComp('ProbeA', 64, 64, 1.0, 10.0, 30.0); } catch (e) {}",
    )
    .map_err(|e| AeError::local(format!("es addComp A: {e}")))?;
    let before_with_item = project_snapshot(ae)?;
    let mut new_h: AEGP_ProjectH = std::ptr::null_mut();
    let f = ae
        .proj()
        .AEGP_NewProject
        .ok_or_else(|| probe_missing("AEGP_NewProject"))?;
    unsafe { probe_check("AEGP_NewProject", f(&mut new_h))? };
    crate::script::execute_script(
        ae,
        "try { app.project.items.addComp('ProbeB', 64, 64, 1.0, 10.0, 30.0); } catch (e) {}",
    )
    .map_err(|e| AeError::local(format!("es addComp B: {e}")))?;
    let after = project_snapshot(ae)?;
    Ok(json!({
        "before": before,
        "before_with_item": before_with_item,
        "new_project_ptr": format!("{new_h:p}"),
        "after": after,
    }))
}
