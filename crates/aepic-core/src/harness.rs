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
