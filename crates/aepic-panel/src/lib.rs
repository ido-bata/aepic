//! aepic-panel — AEGP_PanelSuite registration and macOS view embedding.
//!
//! Spike A scope: a dockable panel with a solid background and a flyout
//! menu item that creates a null layer through AEGP. The CPUI rendering
//! surface (custom `NSView` subclass, `CALayer`/`IOSurface` transfer,
//! input routing) arrives in Spike B; this crate is where it will live.
//!
//! The exported `EntryPointFunc` is the symbol named by the PiPL resource;
//! AE calls it once at plugin load.

use std::panic::{catch_unwind, AssertUnwindSafe};

use aepic_core::plugin::{entry_point, PanelSpec, PluginState};
use aepic_core::{actions, ffi};
use aepic_sys::*;
use objc2::MainThreadMarker;
use objc2_app_kit::{NSColor, NSView};

/// Panel/menu identity. Must match the PiPL `Name` for the plugin bundle.
pub const PLUGIN_NAME: &str = "Aepic Spike A";

/// Flyout command ids handled by [`do_flyout_command`].
const FLYOUT_CREATE_NULL: AEGP_FlyoutMenuCmdID = 1;

/// Plugin entry point exported through the PiPL resource
/// (`CodeMacARM64` / `CodeMacIntel64` = `EntryPointFunc`).
///
/// # Safety
/// Called by After Effects on the main thread with a valid `SPBasicSuite`.
#[no_mangle]
pub unsafe extern "C" fn EntryPointFunc(
    pica_basic_p: *mut SPBasicSuite,
    driver_major_version_l: A_long,
    driver_minor_version_l: A_long,
    aegp_plugin_id: AEGP_PluginID,
    global_refcon_p: *mut AEGP_GlobalRefcon,
) -> A_Err {
    entry_point(
        pica_basic_p,
        driver_major_version_l,
        driver_minor_version_l,
        aegp_plugin_id,
        global_refcon_p,
        PanelSpec {
            name: PLUGIN_NAME,
            create_panel_hook: Some(create_panel_hook),
            create_panel_refcon: std::ptr::null_mut(),
            paint_background: true,
        },
    )
}

/// `AEGP_CreatePanelHook`: AE hands us the parent `NSView` container; we
/// install a solid-colored subview and register the panel function table.
///
/// # Safety
/// Called by AE on the main thread. `container` is a live `NSView*`,
/// `out_function_table`/`out_refcon` are valid out-params.
#[allow(non_snake_case)]
unsafe extern "C" fn create_panel_hook(
    plugin_refcon_p: AEGP_GlobalRefcon,
    refcon_p: AEGP_CreatePanelRefcon,
    container: AEGP_PlatformViewRef,
    _panel_h: AEGP_PanelH,
    out_function_table: *mut AEGP_PanelFunctions1,
    out_refcon: *mut AEGP_PanelRefcon,
) -> A_Err {
    let result = catch_unwind(AssertUnwindSafe(|| -> aepic_core::Result<()> {
        create_panel_hook_inner(
            plugin_refcon_p,
            refcon_p,
            container,
            out_function_table,
            out_refcon,
        )
    }));
    match result {
        Ok(Ok(())) => 0,
        Ok(Err(e)) => {
            ffi::log_error("create panel hook", &e);
            if e.code != 0 {
                e.code
            } else {
                -1
            }
        }
        Err(_) => {
            ffi::log_line("aepic: create panel hook panicked");
            -1
        }
    }
}

fn create_panel_hook_inner(
    plugin_refcon_p: AEGP_GlobalRefcon,
    refcon_p: AEGP_CreatePanelRefcon,
    container: AEGP_PlatformViewRef,
    out_function_table: *mut AEGP_PanelFunctions1,
    out_refcon: *mut AEGP_PanelRefcon,
) -> aepic_core::Result<()> {
    // `AEGP_PlatformViewRef` is `NSView*` on 64-bit macOS. The bindgen type
    // is an opaque stand-in for the same pointer; cast to the objc2 type.
    if container.is_null() {
        return Err(aepic_core::AeError::local("null panel container"));
    }
    let container_view: &NSView = unsafe { &*(container as *mut NSView) };

    let mtm = MainThreadMarker::new()
        .ok_or_else(|| aepic_core::AeError::local("create panel hook off main thread"))?;

    // Solid background proves the panel is rendering inside AE's dock.
    let view = NSView::new(mtm);
    view.setWantsLayer(true);
    if let Some(layer) = view.layer() {
        let color = NSColor::colorWithSRGBRed_green_blue_alpha(0.16, 0.16, 0.19, 1.0);
        layer.setBackgroundColor(Some(&color.CGColor()));
    }
    container_view.addSubview(&view);

    if out_function_table.is_null() || out_refcon.is_null() {
        return Err(aepic_core::AeError::local("null panel out-params"));
    }
    unsafe {
        let table = &mut *out_function_table;
        table.GetSnapSizes = Some(get_snap_sizes);
        table.PopulateFlyout = Some(populate_flyout);
        table.DoFlyoutCommand = Some(do_flyout_command);
        // The create-panel refcon registered at init carries PluginState;
        // hand it to the panel callbacks unchanged.
        *out_refcon = refcon_p as AEGP_PanelRefcon;
    }
    let _ = plugin_refcon_p;
    ffi::log_line("aepic: panel created");
    Ok(())
}

#[allow(non_snake_case)]
unsafe extern "C" fn get_snap_sizes(
    _refcon: AEGP_PanelRefcon,
    snap_sizes: *mut A_LPoint,
    num_sizes_p: *mut A_long,
) -> A_Err {
    if snap_sizes.is_null() || num_sizes_p.is_null() {
        return -1;
    }
    unsafe {
        *snap_sizes = A_LPoint { x: 240, y: 160 };
        *snap_sizes.add(1) = A_LPoint { x: 480, y: 320 };
        *num_sizes_p = 2;
    }
    0
}

#[allow(non_snake_case)]
unsafe extern "C" fn populate_flyout(
    _refcon: AEGP_PanelRefcon,
    items_p: *mut AEGP_FlyoutMenuItem,
    in_out_num_items_p: *mut A_long,
) -> A_Err {
    if items_p.is_null() || in_out_num_items_p.is_null() {
        return -1;
    }
    let capacity = unsafe { *in_out_num_items_p } as usize;
    if capacity == 0 {
        return 0;
    }
    const NAME: &[u8] = b"Create Null Layer\0";
    let item = AEGP_FlyoutMenuItem {
        indent: 1,
        type_: AEGP_FlyoutMenuMarkType_NORMAL as AEGP_FlyoutMenuMarkType,
        enabledB: 1,
        cmdID: FLYOUT_CREATE_NULL,
        utf8NameZ: NAME.as_ptr() as *const A_u_char,
    };
    unsafe {
        *items_p = item;
        *in_out_num_items_p = 1;
    }
    0
}

/// Flyout command dispatch: the Spike-A proof action.
#[allow(non_snake_case)]
unsafe extern "C" fn do_flyout_command(
    refcon: AEGP_PanelRefcon,
    command_id: AEGP_FlyoutMenuCmdID,
) -> A_Err {
    let result = catch_unwind(AssertUnwindSafe(|| -> aepic_core::Result<()> {
        if command_id != FLYOUT_CREATE_NULL {
            return Ok(());
        }
        if refcon.is_null() {
            return Err(aepic_core::AeError::local("null panel refcon"));
        }
        // The refcon is the PluginState pointer registered as the
        // create-panel refcon at init.
        let state = PluginState::from_global_refcon(refcon as AEGP_GlobalRefcon);
        actions::create_null_layer_in_active_comp(state.ae(), "Null")?;
        ffi::log_line("aepic: null layer created");
        Ok(())
    }));
    match result {
        Ok(Ok(())) => 0,
        Ok(Err(e)) => {
            ffi::log_error("flyout command", &e);
            if e.code != 0 {
                e.code
            } else {
                -1
            }
        }
        Err(_) => {
            ffi::log_line("aepic: flyout command panicked");
            -1
        }
    }
}
