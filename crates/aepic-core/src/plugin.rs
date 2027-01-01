//! Plugin registration: menu command, command/update-menu hooks, and the
//! create-panel hook hand-off to aepic-panel.
//!
//! Follows the AEGP_PanelSuite contract proven by the SDK's Panelator
//! sample: a Window-menu command toggles panel visibility, the command
//! hook performs the toggle, the update-menu hook maintains enable state
//! and checkmark, and the create-panel hook (implemented by aepic-panel)
//! receives the parent `NSView` container.

use std::ffi::{CStr, CString};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::rc::{Rc, Weak};

use aepic_sys::*;

use crate::ae::Ae;
use crate::context::AeContext;
use crate::dispatch::Dispatcher;
use crate::error::{check_aerr, AeError, Result};
use crate::ffi::log_line;

/// Opaque plugin state shared with AE through `AEGP_GlobalRefcon`.
///
/// Allocated once at entry, freed by the death hook. `!Send` by virtue of
/// the raw pointers inside `Ae`.
pub struct PluginState {
    lifetime: Option<Rc<()>>,
    /// Heap-allocated so `Dispatcher`/`DispatchHandle`'s `*const Ae`
    /// stays valid after `PluginState` itself moves into its `Box`.
    ae: Box<Ae>,
    /// Main-thread dispatcher; drained by the AEGP idle hook.
    dispatcher: Dispatcher,
    /// Thread-safe handle plugin code uses for all AEGP access.
    context: AeContext,
    command: AEGP_Command,
    /// Extra commands with their AE-assigned command ids, in spec order.
    commands: Vec<(AEGP_Command, &'static PanelCommand)>,
    /// Panel match name (Window-menu identity), kept alive for hook calls.
    match_name: CString,
    /// `PanelSpec::on_idle`, invoked by `dispatch_idle_hook` each cycle.
    on_idle: Option<fn()>,
}

impl Drop for PluginState {
    /// Shut the dispatcher down *before* any field is released.
    ///
    /// Field drop order would free `ae: Box<Ae>` (releasing the AE
    /// suites) before `dispatcher`'s own `Drop` ran `shutdown`, leaving
    /// a window where a surviving `DispatchHandle` clone could enqueue
    /// and wake `AEGP_CauseIdleRoutinesToBeCalled` on the freed `Ae`.
    /// Running `shutdown` here — while `ae` is still alive — closes
    /// that window on every teardown path (`death_hook`, `StateGuard`,
    /// panic unwind).
    fn drop(&mut self) {
        self.lifetime.take();
        self.dispatcher.shutdown();
    }
}

impl PluginState {
    /// Main-thread lifetime check for callbacks that may outlive the refcon.
    /// The guard never retains or grants access to the plugin state.
    #[doc(hidden)]
    pub fn lifetime_check(&self) -> impl Fn() -> bool + 'static {
        let weak: Weak<()> = Rc::downgrade(self.lifetime.as_ref().expect("live plugin state"));
        move || weak.strong_count() != 0
    }

    /// Borrow the plugin state AE passes back as the global refcon.
    ///
    /// # Safety
    /// `ptr` must be a live `PluginState` previously returned by
    /// [`entry_point`], on the AE main thread.
    pub unsafe fn from_global_refcon(ptr: AEGP_GlobalRefcon) -> &'static PluginState {
        &*(ptr as *const PluginState)
    }

    pub fn ae(&self) -> &Ae {
        self.ae.as_ref()
    }

    /// The thread-safe AEGP context handed to plugin code.
    pub fn context(&self) -> &AeContext {
        &self.context
    }

    fn match_name(&self) -> &CStr {
        &self.match_name
    }
}

/// Extra Window-menu command a panel exposes besides the visibility toggle.
///
/// `handler` runs on the AE main thread with the plugin's global refcon,
/// like the built-in hooks.
pub struct PanelCommand {
    /// Menu item text.
    pub name: &'static str,
    /// Command body; return `Ok(())` on success.
    pub handler: unsafe fn(AEGP_GlobalRefcon) -> Result<()>,
}

/// User-facing context handed to the plugin init callback.
///
/// `ae` is the thread-safe AEGP context; all suite access is dispatched
/// to AE's main thread. The context is `Send + Sync` and may be cloned
/// into worker threads.
pub struct PluginContext<'a> {
    /// Thread-safe handle for all AEGP operations.
    pub ae: AeContext,
    match_name: &'a CStr,
}

impl PluginContext<'_> {
    /// AEGP match name this plugin registered under.
    pub fn match_name(&self) -> &str {
        self.match_name.to_str().unwrap_or("")
    }
}

/// Everything `entry_point` needs from the panel crate.
pub struct PanelSpec {
    /// Window-menu command text and panel display name.
    pub name: &'static str,
    /// AEGP match name for panel registration, visibility toggles, and
    /// the `$$$/AE/AEGP/Name/` resource pairing (`aepic.toml`
    /// `plugin.match_name`).
    pub match_name: &'static str,
    /// Panel-side create-panel hook (aepic-panel's NSView embedding).
    pub create_panel_hook: AEGP_CreatePanelHook,
    /// Refcon handed to `create_panel_hook` (may be null).
    pub create_panel_refcon: AEGP_CreatePanelRefcon,
    /// `in_paint_backgroundB` for `AEGP_RegisterCreatePanelHook`.
    pub paint_background: bool,
    /// Additional Window-menu commands dispatched to `handler`.
    pub commands: &'static [PanelCommand],
    /// Optional plugin init callback, invoked once after registration on
    /// the AE main thread. Use it to start worker threads or register
    /// feature state; return `Err` to fail plugin load.
    pub init: Option<fn(&PluginContext<'_>) -> Result<()>>,
    /// Extra work invoked on every AEGP idle cycle after the dispatch
    /// queue drains. AEGP permits only one idle hook per plugin, so
    /// features needing idle-time polling (e.g. the e2e file protocol)
    /// attach here instead of registering a second `AEGP_IdleHook` —
    /// a second registration fails AE's plugin verification and pops a
    /// modal dialog during plugin scan.
    pub on_idle: Option<fn()>,
}

/// Plugin entry point body. Called from aepic-panel's exported
/// `EntryPointFunc`; returns `A_Err` (0 on success).
///
/// # Safety
/// `spbasic` must be the `SPBasicSuite` AE passed to the plugin entry;
/// `global_refconP` must be AE's out-pointer. Runs on the AE main thread.
pub unsafe fn entry_point(
    spbasic: *const SPBasicSuite,
    _driver_major_version_l: A_long,
    _driver_minor_version_l: A_long,
    plugin_id: AEGP_PluginID,
    global_refcon_p: *mut AEGP_GlobalRefcon,
    panel: PanelSpec,
) -> A_Err {
    match catch_unwind(AssertUnwindSafe(|| {
        entry_point_inner(spbasic, plugin_id, global_refcon_p, panel)
    })) {
        Ok(Ok(())) => 0,
        Ok(Err(e)) => {
            log_line(&format!("aepic: plugin init failed: {e}"));
            if e.code != 0 {
                e.code
            } else {
                -1
            }
        }
        Err(_) => {
            log_line("aepic: plugin init panicked");
            -1
        }
    }
}

unsafe fn entry_point_inner(
    spbasic: *const SPBasicSuite,
    plugin_id: AEGP_PluginID,
    global_refcon_p: *mut AEGP_GlobalRefcon,
    panel: PanelSpec,
) -> Result<()> {
    if global_refcon_p.is_null() {
        return Err(AeError::local("null global_refcon_p"));
    }

    // `Ae` is boxed before the dispatcher takes its address: `PluginState`
    // is itself boxed below, and a moved `Ae` would leave the dispatcher's
    // `*const Ae` dangling.
    let ae = Box::new(Ae::new(spbasic, plugin_id)?);
    let dispatcher = Dispatcher::new(&ae);
    let context = AeContext::new(dispatcher.context());
    let command = ae.add_window_command(panel.name)?;
    let mut commands = Vec::with_capacity(panel.commands.len());
    for spec in panel.commands {
        commands.push((ae.add_window_command(spec.name)?, spec));
    }

    // Menu command -> toggle panel visibility.
    let register = ae.register();
    let register_command_hook = register
        .AEGP_RegisterCommandHook
        .ok_or_else(|| AeError::local("AEGP_RegisterCommandHook missing"))?;
    let register_update_menu_hook = register
        .AEGP_RegisterUpdateMenuHook
        .ok_or_else(|| AeError::local("AEGP_RegisterUpdateMenuHook missing"))?;
    let register_death_hook = register
        .AEGP_RegisterDeathHook
        .ok_or_else(|| AeError::local("AEGP_RegisterDeathHook missing"))?;

    let match_name =
        CString::new(panel.match_name).map_err(|_| AeError::local("match name contains NUL"))?;

    let extra_command_ids: Vec<AEGP_Command> = commands.iter().map(|c| c.0).collect();

    let state = Box::new(PluginState {
        lifetime: Some(Rc::new(())),
        ae,
        dispatcher,
        context,
        command,
        commands,
        match_name,
        on_idle: panel.on_idle,
    });
    let state_ptr = Box::into_raw(state);
    let global_refcon = state_ptr as AEGP_GlobalRefcon;
    // Reclaims `state_ptr` if registration fails before the death hook
    // takes ownership (see `guard.0 = null` below).
    let mut guard = StateGuard(state_ptr);

    // Command hook fires when our Window-menu command is invoked. The hook
    // is registered per command id, so every PanelSpec command needs its
    // own registration (see Panelator's per-command RegisterCommandHook).
    check_aerr(
        "AEGP_RegisterCommandHook",
        register_command_hook(
            plugin_id,
            AEGP_HP_BeforeAE as AEGP_HookPriority,
            command,
            Some(command_hook),
            std::ptr::null_mut(),
        ),
    )?;
    for extra_command in &extra_command_ids {
        check_aerr(
            "AEGP_RegisterCommandHook",
            register_command_hook(
                plugin_id,
                AEGP_HP_BeforeAE as AEGP_HookPriority,
                *extra_command,
                Some(command_hook),
                std::ptr::null_mut(),
            ),
        )?;
    }
    check_aerr(
        "AEGP_RegisterUpdateMenuHook",
        register_update_menu_hook(plugin_id, Some(update_menu_hook), std::ptr::null_mut()),
    )?;

    // Idle hook drains the dispatch queue so worker threads can reach AE.
    // `AEGP_CauseIdleRoutinesToBeCalled` (called by DispatchHandle) wakes
    // AE when jobs arrive; the hook itself is cheap when the queue is
    // empty.
    let register_idle = (*state_ptr)
        .ae
        .register()
        .AEGP_RegisterIdleHook
        .ok_or_else(|| AeError::local("AEGP_RegisterIdleHook missing"))?;
    check_aerr(
        "AEGP_RegisterIdleHook",
        register_idle(
            plugin_id,
            Some(dispatch_idle_hook),
            state_ptr as AEGP_IdleRefcon,
        ),
    )?;

    // Panel creation is delegated to aepic-panel; the global refcon lets the
    // hook reach `PluginState` (and thus `Ae`) when needed.
    let ae = &(*state_ptr).ae;
    ae.register_create_panel_hook(
        panel.match_name,
        panel.create_panel_hook,
        state_ptr as AEGP_CreatePanelRefcon,
    )?;

    // Death hook goes last: once it is registered, AE owns `state_ptr`'s
    // lifetime and `guard` must not reclaim it. Any failure above this
    // point drops the guard and frees the state — the death hook was
    // never registered, so there is no double-free.
    check_aerr(
        "AEGP_RegisterDeathHook",
        register_death_hook(plugin_id, Some(death_hook), state_ptr as AEGP_DeathRefcon),
    )?;
    guard.0 = std::ptr::null_mut();

    *global_refcon_p = global_refcon;
    log_line(&format!("aepic: plugin '{}' registered", panel.name));

    if let Some(init) = panel.init {
        let ctx = PluginContext {
            ae: (*state_ptr).context.clone(),
            match_name: (*state_ptr).match_name(),
        };
        let result = catch_unwind(AssertUnwindSafe(|| init(&ctx)));
        match result {
            Ok(Ok(())) => {}
            Ok(Err(e)) => {
                log_line(&format!("aepic: plugin init callback failed: {e}"));
                return Err(e);
            }
            Err(_) => {
                log_line("aepic: plugin init callback panicked");
                return Err(AeError::local("plugin init callback panicked"));
            }
        }
    }
    Ok(())
}

/// Reclaims a `Box::into_raw`'d `PluginState` on scope exit unless
/// disarmed. Used to avoid leaking plugin state when registration
/// fails before the death hook takes ownership.
struct StateGuard(*mut PluginState);

impl Drop for StateGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            drop(unsafe { Box::from_raw(self.0) });
        }
    }
}

/// Window-menu command dispatch: toggle our panel's visibility.
#[allow(non_snake_case)]
unsafe extern "C" fn command_hook(
    plugin_refconP: AEGP_GlobalRefcon,
    _refconP: AEGP_CommandRefcon,
    command: AEGP_Command,
    _hook_priority: AEGP_HookPriority,
    _already_handledB: A_Boolean,
    handledPB: *mut A_Boolean,
) -> A_Err {
    if plugin_refconP.is_null() {
        return 0;
    }
    let result = catch_unwind(AssertUnwindSafe(|| -> Result<()> {
        let state = PluginState::from_global_refcon(plugin_refconP);
        if command == state.command {
            state
                .ae
                .toggle_panel(state.match_name().to_str().unwrap_or(""))?;
            if !handledPB.is_null() {
                *handledPB = 1;
            }
        } else if let Some((_, spec)) = state.commands.iter().find(|(id, _)| *id == command) {
            (spec.handler)(plugin_refconP)?;
            if !handledPB.is_null() {
                *handledPB = 1;
            }
        }
        Ok(())
    }));
    match result {
        Ok(Ok(())) => 0,
        Ok(Err(e)) => {
            log_line(&format!("aepic: command hook failed: {e}"));
            if e.code != 0 {
                e.code
            } else {
                -1
            }
        }
        Err(_) => {
            log_line("aepic: command hook panicked");
            -1
        }
    }
}

/// UpdateMenuHook: keep the menu command enabled and reflect panel state
/// with a checkmark, mirroring the Panelator sample.
#[allow(non_snake_case)]
unsafe extern "C" fn update_menu_hook(
    plugin_refconP: AEGP_GlobalRefcon,
    _refconP: AEGP_UpdateMenuRefcon,
    _active_window: AEGP_WindowType,
) -> A_Err {
    if plugin_refconP.is_null() {
        return 0;
    }
    let result = catch_unwind(AssertUnwindSafe(|| -> Result<()> {
        let state = PluginState::from_global_refcon(plugin_refconP);
        state.ae.set_command_enabled(state.command, true)?;
        for (command, _) in &state.commands {
            state.ae.set_command_enabled(*command, true)?;
        }
        let (shown, front) = state
            .ae
            .panel_visibility(state.match_name().to_str().unwrap_or(""))?;
        state.ae.check_mark_command(state.command, shown && front)?;
        Ok(())
    }));
    match result {
        Ok(Ok(())) => 0,
        Ok(Err(e)) => {
            log_line(&format!("aepic: update menu hook failed: {e}"));
            if e.code != 0 {
                e.code
            } else {
                -1
            }
        }
        Err(_) => {
            log_line("aepic: update menu hook panicked");
            -1
        }
    }
}

/// IdleHook: drain queued dispatcher jobs on the AE main thread.
#[allow(non_snake_case)]
unsafe extern "C" fn dispatch_idle_hook(
    plugin_refconP: AEGP_GlobalRefcon,
    _refconP: AEGP_IdleRefcon,
    _max_sleepPL: *mut A_long,
) -> A_Err {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if !plugin_refconP.is_null() {
            let state = PluginState::from_global_refcon(plugin_refconP);
            state.dispatcher.drain();
            state.context.sample_selection();
            if let Some(on_idle) = state.on_idle {
                let _ = catch_unwind(AssertUnwindSafe(on_idle));
            }
        }
    }));
    0
}

/// DeathHook: free `PluginState` (and release the acquired suites) when AE
/// unloads the plugin.
#[allow(non_snake_case)]
unsafe extern "C" fn death_hook(
    _plugin_refconP: AEGP_GlobalRefcon,
    refconP: AEGP_DeathRefcon,
) -> A_Err {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if !refconP.is_null() {
            drop(Box::from_raw(refconP as *mut PluginState));
        }
    }));
    0
}
