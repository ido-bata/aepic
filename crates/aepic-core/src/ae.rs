//! Safe-ish wrapper over the AEGP suite function tables.
//!
//! All AEGP entry points must run on the After Effects main thread. The
//! `Ae` handle is deliberately `!Send`/`!Sync` (it holds raw pointers) so
//! the type system prevents moving it to worker threads; background work
//! is expected to go through the idle-hook dispatcher added in a later
//! spike.

use std::cell::Cell;
use std::ptr::NonNull;

use aepic_sys::*;

use crate::error::{check_aerr, Result};

/// Suite name/version pairs, mirroring the `#define`s in AE_GeneralPlug.h.
/// Versions are the *frozen* numbers AE negotiates, not the header macros'
/// "current" values where they differ.
mod suite {
    pub const REGISTER: (&str, i32) = ("AEGP Register Suite", 6);
    pub const COMMAND: (&str, i32) = ("AEGP Command Suite", 1);
    pub const PANEL: (&str, i32) = ("AEGP Workspace Panel Suite", 1);
    pub const ITEM: (&str, i32) = ("AEGP Item Suite", 14);
    pub const COMP: (&str, i32) = ("AEGP Comp Suite", 27);
    pub const UTILITY: (&str, i32) = ("AEGP Utility Suite", 13);
    pub const MEMORY: (&str, i32) = ("AEGP Memory Suite", 1);
    pub const PROJ: (&str, i32) = ("AEGP Proj Suite", 9);
    pub const LAYER: (&str, i32) = ("AEGP Layer Suite", 15);
    pub const STREAM: (&str, i32) = ("AEGP Stream Suite", 12);
    pub const KEYFRAME: (&str, i32) = ("AEGP Keyframe Suite", 5);
    pub const COLLECTION: (&str, i32) = ("AEGP Collection Suite", 2);
    pub const APPEARANCE: (&str, i32) = ("PF AE App Suite", 6);
}

#[derive(Clone, Copy)]
enum AppearanceSuite {
    Unavailable,
    Acquiring,
    Acquired(NonNull<PFAppSuite4>),
}

/// Borrowed view of the AEGP suites aepic uses.
///
/// Raw pointers into AE-owned suite tables. Valid for the lifetime of the
/// plugin; suites are reference-counted by `AcquireSuite`/`ReleaseSuite`.
///
/// `Ae` is `!Send`/`!Sync`: every suite call must run on the AE main
/// thread. Worker threads go through [`crate::AeContext`], which
/// marshals calls onto the main thread via the idle hook.
///
/// ```compile_fail
/// use aepic_core::Ae;
/// fn needs_send<T: Send>() {}
/// // `&Ae` is `!Send` — suite access is main-thread only:
/// needs_send::<&Ae>();
/// ```
pub struct Ae {
    spbasic: *const SPBasicSuite,
    plugin_id: AEGP_PluginID,
    register: *const AEGP_RegisterSuite5,
    command: *const AEGP_CommandSuite1,
    panel: *const AEGP_PanelSuite1,
    item: *const AEGP_ItemSuite9,
    comp: *const AEGP_CompSuite13,
    utility: *const AEGP_UtilitySuite6,
    memory: *const AEGP_MemorySuite1,
    proj: *const AEGP_ProjSuite6,
    layer: *const AEGP_LayerSuite9,
    stream: *const AEGP_StreamSuite7,
    keyframe: *const AEGP_KeyframeSuite5,
    collection: *const AEGP_CollectionSuite2,
    appearance: Cell<AppearanceSuite>,
}

unsafe fn acquire_suite(
    spbasic: &SPBasicSuite,
    name: &str,
    version: i32,
) -> Result<NonNull<std::ffi::c_void>> {
    let name_z = crate::error::utf8_z(name)?;
    let mut table = std::ptr::null();
    let acquire = spbasic
        .AcquireSuite
        .ok_or_else(|| crate::error::AeError::local("SPBasicSuite.AcquireSuite missing"))?;
    check_aerr(
        &format!("AcquireSuite({name} v{version})"),
        acquire(name_z.as_ptr(), version, &mut table),
    )?;
    NonNull::new(table.cast_mut()).ok_or_else(|| {
        crate::error::AeError::local(format!("AcquireSuite({name} v{version}) returned null"))
    })
}

impl Ae {
    /// Acquire the suites aepic needs. Must be called on the AE main thread
    /// during plugin init.
    ///
    /// # Safety
    /// `spbasic` must be the valid `SPBasicSuite` AE passed to the plugin
    /// entry point.
    pub unsafe fn new(spbasic: *const SPBasicSuite, plugin_id: AEGP_PluginID) -> Result<Ae> {
        let spbasic = spbasic
            .as_ref()
            .ok_or_else(|| crate::error::AeError::local("null SPBasicSuite"))?;

        const SPECS: [(&str, i32); 12] = [
            suite::REGISTER,
            suite::COMMAND,
            suite::PANEL,
            suite::ITEM,
            suite::COMP,
            suite::UTILITY,
            suite::MEMORY,
            suite::PROJ,
            suite::LAYER,
            suite::STREAM,
            suite::KEYFRAME,
            suite::COLLECTION,
        ];

        // Acquire in SPECS order; on failure release whatever was taken so
        // a rejected plugin init does not leak suite references.
        let mut tables = Vec::with_capacity(SPECS.len());
        for (name, version) in SPECS {
            match acquire_suite(spbasic, name, version) {
                Ok(p) => tables.push(p.as_ptr()),
                Err(e) => {
                    if let Some(release) = spbasic.ReleaseSuite {
                        for (n, v) in SPECS.iter().take(tables.len()) {
                            if let Ok(nz) = std::ffi::CString::new(*n) {
                                release(nz.as_ptr(), *v);
                            }
                        }
                    }
                    return Err(e);
                }
            }
        }

        Ok(Ae {
            spbasic,
            plugin_id,
            register: tables[0] as *const AEGP_RegisterSuite5,
            command: tables[1] as *const AEGP_CommandSuite1,
            panel: tables[2] as *const AEGP_PanelSuite1,
            item: tables[3] as *const AEGP_ItemSuite9,
            comp: tables[4] as *const AEGP_CompSuite13,
            utility: tables[5] as *const AEGP_UtilitySuite6,
            memory: tables[6] as *const AEGP_MemorySuite1,
            proj: tables[7] as *const AEGP_ProjSuite6,
            layer: tables[8] as *const AEGP_LayerSuite9,
            stream: tables[9] as *const AEGP_StreamSuite7,
            keyframe: tables[10] as *const AEGP_KeyframeSuite5,
            collection: tables[11] as *const AEGP_CollectionSuite2,
            appearance: Cell::new(AppearanceSuite::Unavailable),
        })
    }

    pub fn plugin_id(&self) -> AEGP_PluginID {
        self.plugin_id
    }

    /// `AEGP_RegisterSuite5` table.
    pub(crate) fn register(&self) -> &AEGP_RegisterSuite5 {
        unsafe { &*self.register }
    }

    /// `AEGP_CommandSuite1` table.
    pub(crate) fn command(&self) -> &AEGP_CommandSuite1 {
        unsafe { &*self.command }
    }

    /// `AEGP_PanelSuite1` table.
    pub(crate) fn panel(&self) -> &AEGP_PanelSuite1 {
        unsafe { &*self.panel }
    }

    /// `AEGP_ItemSuite9` table.
    pub(crate) fn item(&self) -> &AEGP_ItemSuite9 {
        unsafe { &*self.item }
    }

    /// `AEGP_CompSuite13` table.
    pub(crate) fn comp(&self) -> &AEGP_CompSuite13 {
        unsafe { &*self.comp }
    }

    /// `AEGP_UtilitySuite6` table.
    pub(crate) fn utility(&self) -> &AEGP_UtilitySuite6 {
        unsafe { &*self.utility }
    }

    /// `AEGP_MemorySuite1` table.
    pub(crate) fn memory(&self) -> &AEGP_MemorySuite1 {
        unsafe { &*self.memory }
    }

    /// `AEGP_ProjSuite6` table.
    pub(crate) fn proj(&self) -> &AEGP_ProjSuite6 {
        unsafe { &*self.proj }
    }

    /// `AEGP_LayerSuite9` table.
    pub(crate) fn layer(&self) -> &AEGP_LayerSuite9 {
        unsafe { &*self.layer }
    }

    /// `AEGP_StreamSuite7` table.
    pub(crate) fn stream(&self) -> &AEGP_StreamSuite7 {
        unsafe { &*self.stream }
    }

    /// `AEGP_KeyframeSuite5` table.
    pub(crate) fn keyframe(&self) -> &AEGP_KeyframeSuite5 {
        unsafe { &*self.keyframe }
    }

    /// `AEGP_CollectionSuite2` table.
    pub(crate) fn collection(&self) -> &AEGP_CollectionSuite2 {
        unsafe { &*self.collection }
    }

    /// Attempt this optional acquisition only when a native sample is due.
    pub(crate) fn appearance(&self) -> Option<&PFAppSuite4> {
        let table = match self.appearance.get() {
            AppearanceSuite::Acquired(table) => table,
            AppearanceSuite::Acquiring => return None,
            AppearanceSuite::Unavailable => {
                self.appearance.set(AppearanceSuite::Acquiring);
                let (name, version) = suite::APPEARANCE;
                let acquired = unsafe { acquire_suite(&*self.spbasic, name, version) };
                self.appearance.set(match acquired {
                    Ok(table) => AppearanceSuite::Acquired(table.cast()),
                    Err(_) => AppearanceSuite::Unavailable,
                });
                acquired.ok()?.cast()
            }
        };
        // Ae alone holds the acquisition; the table cannot outlive this borrow.
        Some(unsafe { table.as_ref() })
    }

    /// Wake AE's idle routines. Safe to call from any thread (the SDK
    /// documents `AEGP_CauseIdleRoutinesToBeCalled` as thread-safe and
    /// asynchronous); used by the background dispatcher.
    pub(crate) fn cause_idle(&self) {
        let f = self.utility().AEGP_CauseIdleRoutinesToBeCalled;
        if let Some(f) = f {
            unsafe {
                let _ = f();
            }
        }
    }

    /// Insert a command into the Window menu and return its command id.
    pub(crate) fn add_window_command(&self, name: &str) -> Result<AEGP_Command> {
        let mut command: AEGP_Command = 0;
        let f = self
            .command()
            .AEGP_GetUniqueCommand
            .ok_or_else(|| crate::error::AeError::local("GetUniqueCommand missing"))?;
        unsafe { check_aerr("AEGP_GetUniqueCommand", f(&mut command))? };

        let name_z = crate::error::utf8_z(name)?;
        let f = self
            .command()
            .AEGP_InsertMenuCommand
            .ok_or_else(|| crate::error::AeError::local("InsertMenuCommand missing"))?;
        unsafe {
            check_aerr(
                "AEGP_InsertMenuCommand",
                f(
                    command,
                    name_z.as_ptr(),
                    AEGP_Menu_WINDOW as AEGP_MenuID,
                    AEGP_MENU_INSERT_SORTED as A_long,
                ),
            )?
        };
        Ok(command)
    }

    /// Register the plugin's create-panel hook with AE.
    pub(crate) fn register_create_panel_hook(
        &self,
        match_name: &str,
        hook: AEGP_CreatePanelHook,
        refcon: AEGP_CreatePanelRefcon,
    ) -> Result<()> {
        let match_z = crate::error::utf8_z(match_name)?;
        let bytes = match_z.as_bytes_with_nul();
        // A_u_char is UTF-8 on all supported hosts.
        let name_ptr = bytes.as_ptr() as *const A_u_char;
        let f = self
            .panel()
            .AEGP_RegisterCreatePanelHook
            .ok_or_else(|| crate::error::AeError::local("RegisterCreatePanelHook missing"))?;
        unsafe {
            check_aerr(
                "AEGP_RegisterCreatePanelHook",
                f(self.plugin_id, name_ptr, hook, refcon, 1),
            )?
        };
        Ok(())
    }

    /// Show/hide the panel tab, mirroring the Window-menu command.
    pub fn toggle_panel(&self, match_name: &str) -> Result<()> {
        let match_z = crate::error::utf8_z(match_name)?;
        let name_ptr = match_z.as_bytes_with_nul().as_ptr() as *const A_u_char;
        let f = self
            .panel()
            .AEGP_ToggleVisibility
            .ok_or_else(|| crate::error::AeError::local("AEGP_ToggleVisibility missing"))?;
        unsafe { check_aerr("AEGP_ToggleVisibility", f(name_ptr)) }
    }

    /// Register an AEGP idle hook, invoked on AE's idle cycle.
    pub fn register_idle_hook(&self, hook: AEGP_IdleHook) -> Result<()> {
        let f = self
            .register()
            .AEGP_RegisterIdleHook
            .ok_or_else(|| crate::error::AeError::local("RegisterIdleHook missing"))?;
        unsafe {
            check_aerr(
                "AEGP_RegisterIdleHook",
                f(self.plugin_id, hook, std::ptr::null_mut()),
            )
        }
    }

    /// Whether the panel tab is shown / frontmost (for menu checkmarks).
    pub fn panel_visibility(&self, match_name: &str) -> Result<(bool, bool)> {
        let match_z = crate::error::utf8_z(match_name)?;
        let name_ptr = match_z.as_bytes_with_nul().as_ptr() as *const A_u_char;
        let f = self
            .panel()
            .AEGP_IsShown
            .ok_or_else(|| crate::error::AeError::local("AEGP_IsShown missing"))?;
        let mut shown: A_Boolean = 0;
        let mut front: A_Boolean = 0;
        unsafe { check_aerr("AEGP_IsShown", f(name_ptr, &mut shown, &mut front))? };
        Ok((shown != 0, front != 0))
    }

    /// Enable/disable/check-mark a menu command (UpdateMenuHook support).
    pub fn set_command_enabled(&self, command: AEGP_Command, enabled: bool) -> Result<()> {
        let suite = self.command();
        let f = if enabled {
            suite.AEGP_EnableCommand
        } else {
            suite.AEGP_DisableCommand
        }
        .ok_or_else(|| crate::error::AeError::local("command enable/disable missing"))?;
        unsafe { check_aerr("AEGP_Enable/DisableCommand", f(command)) }
    }

    pub fn check_mark_command(&self, command: AEGP_Command, checked: bool) -> Result<()> {
        let f = self
            .command()
            .AEGP_CheckMarkMenuCommand
            .ok_or_else(|| crate::error::AeError::local("CheckMarkMenuCommand missing"))?;
        unsafe {
            check_aerr(
                "AEGP_CheckMarkMenuCommand",
                f(command, checked as A_Boolean),
            )
        }
    }
}

impl Drop for Ae {
    fn drop(&mut self) {
        // Best-effort suite release; runs during AE shutdown where Acquire/
        // Release may already be unreliable, so errors are ignored.
        unsafe {
            if let Some(release) = (*self.spbasic).ReleaseSuite {
                if matches!(self.appearance.get(), AppearanceSuite::Acquired(_)) {
                    let (name, version) = suite::APPEARANCE;
                    if let Ok(name_z) = std::ffi::CString::new(name) {
                        release(name_z.as_ptr(), version);
                    }
                }
                for (name, version) in [
                    suite::REGISTER,
                    suite::COMMAND,
                    suite::PANEL,
                    suite::ITEM,
                    suite::COMP,
                    suite::UTILITY,
                    suite::MEMORY,
                    suite::PROJ,
                    suite::LAYER,
                    suite::STREAM,
                    suite::KEYFRAME,
                    suite::COLLECTION,
                ] {
                    if let Ok(name_z) = std::ffi::CString::new(name) {
                        release(name_z.as_ptr(), version);
                    }
                }
            }
        }
    }
}

/// RAII undo group. `AEGP_StartUndoGroup` must be balanced by
/// `AEGP_EndUndoGroup`; dropping the guard without `end` still ends it.
pub struct UndoGroup<'a> {
    ae: &'a Ae,
    ended: bool,
}

impl<'a> UndoGroup<'a> {
    /// Start an undo group named `name` (shown in AE's Edit > Undo menu).
    pub fn begin(ae: &'a Ae, name: &str) -> Result<UndoGroup<'a>> {
        let name_z = crate::error::utf8_z(name)?;
        let f = ae
            .utility()
            .AEGP_StartUndoGroup
            .ok_or_else(|| crate::error::AeError::local("AEGP_StartUndoGroup missing"))?;
        unsafe { check_aerr("AEGP_StartUndoGroup", f(name_z.as_ptr()))? };
        Ok(UndoGroup { ae, ended: false })
    }

    /// End the group early; returns any `AEGP_EndUndoGroup` error.
    pub fn end(mut self) -> Result<()> {
        self.finish()
    }

    fn finish(&mut self) -> Result<()> {
        if self.ended {
            return Ok(());
        }
        self.ended = true;
        let f = self
            .ae
            .utility()
            .AEGP_EndUndoGroup
            .ok_or_else(|| crate::error::AeError::local("AEGP_EndUndoGroup missing"))?;
        unsafe { check_aerr("AEGP_EndUndoGroup", f()) }
    }
}

impl Drop for UndoGroup<'_> {
    fn drop(&mut self) {
        // Errors during drop are logged, not propagated.
        if let Err(e) = self.finish() {
            eprintln!("aepic: failed to end undo group: {e}");
        }
    }
}

#[cfg(test)]
mod appearance_tests {
    use super::*;
    use std::ffi::{c_char, c_void, CStr};

    thread_local! {
        static ATTEMPTS: Cell<usize> = const { Cell::new(0) };
        static RELEASES: Cell<usize> = const { Cell::new(0) };
    }

    unsafe extern "C" fn acquire(
        name: *const c_char,
        version: i32,
        out: *mut *const c_void,
    ) -> i32 {
        static TABLE: PFAppSuite4 = unsafe { std::mem::zeroed() };
        if CStr::from_ptr(name).to_bytes() == suite::APPEARANCE.0.as_bytes() {
            let attempts = ATTEMPTS.with(|count| count.replace(count.get() + 1));
            if attempts == 0 || version != suite::APPEARANCE.1 {
                return -1;
            }
        }
        // The test never dereferences the stand-in for a required suite.
        *out = std::ptr::from_ref(&TABLE).cast();
        0
    }

    unsafe extern "C" fn release(name: *const c_char, version: i32) -> i32 {
        if CStr::from_ptr(name).to_bytes() == suite::APPEARANCE.0.as_bytes() {
            if version != suite::APPEARANCE.1 {
                return -1;
            }
            RELEASES.with(|count| count.set(count.get() + 1));
        }
        0
    }

    #[test]
    fn optional_suite_is_retried_cached_and_released_only_on_success() {
        let basic = SPBasicSuite {
            AcquireSuite: Some(acquire),
            ReleaseSuite: Some(release),
            ..unsafe { std::mem::zeroed() }
        };
        let ae = unsafe { Ae::new(&basic, 0) }.unwrap();
        assert_eq!(ATTEMPTS.with(Cell::get), 0);
        assert!(ae.appearance().is_none());
        drop(ae);
        assert_eq!(RELEASES.with(Cell::get), 0);

        let ae = unsafe { Ae::new(&basic, 0) }.unwrap();
        let first = ae.appearance().unwrap();
        assert!(std::ptr::eq(first, ae.appearance().unwrap()));
        assert_eq!(ATTEMPTS.with(Cell::get), 2);
        drop(ae);
        assert_eq!(RELEASES.with(Cell::get), 1);
    }
}
