//! aepic-panel — AEGP_PanelSuite registration and macOS view embedding.
//!
//! Spike A scope: a dockable panel with a solid background and a flyout
//! menu item that creates a null layer through AEGP. The CPUI rendering
//! surface (custom `NSView` subclass, `CALayer`/`IOSurface` transfer,
//! input routing) arrives in Spike B; this crate is where it will live.
//!
//! The PiPL resource names `AEGPEntryPointFunc` as the entry (the convention
//! of shipping third-party AEGP plugins); it forwards to `EntryPointFunc`,
//! the body wrapping `aepic_core`'s registration. AE 2027 additionally
//! discovers the plugin through `PluginDataEntryFunction3`, so the identity
//! PiPL normally carried in `.rsrc` is also reported from these exports.

// The panel embeds an AppKit view, so the whole crate only exists on macOS.
// Off-Apple targets compile to an empty cdylib, keeping SDK-independent CI
// (Linux) able to build the workspace.
#![cfg(target_os = "macos")]

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicUsize, Ordering};

use aepic_core::plugin::{entry_point, PanelCommand, PanelSpec, PluginState};
use aepic_core::{actions, ffi};
use aepic_sys::*;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{define_class, msg_send, sel, ClassType, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{NSButton, NSColor, NSView};
use objc2_foundation::{ns_string, NSObjectProtocol, NSPoint, NSRect, NSSize};

static PANEL_REFCON: AtomicUsize = AtomicUsize::new(0);

#[derive(Default)]
struct PanelViewIvars;

define_class!(
    // SAFETY: NSView has no subclassing requirements for this use; the class
    // does not implement Drop and only touches AE objects on the main thread.
    #[unsafe(super = NSView)]
    #[thread_kind = MainThreadOnly]
    #[ivars = PanelViewIvars]
    struct AepicPanelView;

    // SAFETY: NSObjectProtocol has no safety requirements.
    unsafe impl NSObjectProtocol for AepicPanelView {}

    impl AepicPanelView {
        #[unsafe(method(createNullLayer:))]
        fn create_null_layer(&self, _sender: Option<&AnyObject>) {
            let result = catch_unwind(AssertUnwindSafe(|| {
                let raw = PANEL_REFCON.load(Ordering::SeqCst);
                if raw == 0 {
                    return Err(aepic_core::AeError::local("null panel refcon"));
                }
                create_null_layer(raw as AEGP_GlobalRefcon)
            }));
            match result {
                Ok(Ok(())) => {}
                Ok(Err(e)) => {
                    ffi::log_error("button action", &e);
                }
                Err(_) => {
                    ffi::log_line("aepic: button action panicked");
                }
            }
        }
    }
);

/// Shared Spike-A proof action: one null layer in the active comp, through
/// the same AEGP path for the panel button and the Window-menu command.
fn create_null_layer(refcon: AEGP_GlobalRefcon) -> aepic_core::Result<()> {
    // SAFETY: `refcon` is the live PluginState registered at entry; both
    // callers run on the AE main thread while the plugin is loaded.
    let state = unsafe { PluginState::from_global_refcon(refcon) };
    actions::create_null_layer_in_active_comp(state.ae(), "Null")?;
    ffi::log_line("aepic: null layer created");
    Ok(())
}

/// Window-menu command dispatch target (see [`PanelCommand`]).
///
/// # Safety
/// Called by AE on the main thread with the plugin's global refcon.
unsafe fn create_null_layer_command(refcon: AEGP_GlobalRefcon) -> aepic_core::Result<()> {
    create_null_layer(refcon)
}

static PANEL_COMMANDS: &[PanelCommand] = &[PanelCommand {
    name: "Create Null Layer",
    handler: create_null_layer_command,
}];

impl AepicPanelView {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(PanelViewIvars);
        // SAFETY: NSView's `init` signature is correct.
        unsafe { msg_send![super(this), init] }
    }
}

/// Panel/menu identity. Must match the PiPL `Name` for the plugin bundle.
pub const PLUGIN_NAME: &str = "Aepic Spike A";

// NUL-terminated identity strings reported through `PluginDataEntryFunction`.
const PLUGIN_NAME_Z: &[u8] = b"$$$/AE/AEGP/Name/AepicSpikeA=Aepic Spike A\0";
const PLUGIN_MATCH_NAME_Z: &[u8] = b"AepicSpikeA\0";
const PLUGIN_CATEGORY_Z: &[u8] = b"General Plugin\0";
const PLUGIN_ENTRY_POINT_Z: &[u8] = b"EntryPointFunc\0";

/// PiPL `Kind` for AEGP panels (`AEGP` = `'AEgx'` in `AE_General.r`).
const KIND_AEGP: A_long = 0x4145_6778;
/// `AE_RESERVED_INFO` from the SDK's `entry.h`.
const AE_RESERVED_INFO: A_long = 8;

/// `PluginDataEntryFunction` discovery (AE_PluginData.h). AE 2027 reads PiPL
/// data through this export instead of the bundle `.rsrc`, so the plugin
/// reports its identity here in addition to shipping the `.rsrc`.
type PfPluginDataPtr = *mut std::ffi::c_void;

type PluginDataCb1 = unsafe extern "C" fn(
    in_ptr: PfPluginDataPtr,
    name: *const A_u_char,
    match_name: *const A_u_char,
    category: *const A_u_char,
    entry_point: *const A_u_char,
    kind: A_long,
    api_major: A_long,
    api_minor: A_long,
    reserved_info: A_long,
) -> A_Err;

type PluginDataCb2 = unsafe extern "C" fn(
    in_ptr: PfPluginDataPtr,
    name: *const A_u_char,
    match_name: *const A_u_char,
    category: *const A_u_char,
    entry_point: *const A_u_char,
    kind: A_long,
    api_major: A_long,
    api_minor: A_long,
    reserved_info: A_long,
    support_url: *const A_u_char,
) -> A_Err;

type PluginDataCb3 = unsafe extern "C" fn(
    in_ptr: PfPluginDataPtr,
    name: *const A_u_char,
    match_name: *const A_u_char,
    category: *const A_u_char,
    entry_point: *const A_u_char,
    kind: A_long,
    api_major: A_long,
    api_minor: A_long,
    reserved_info: A_long,
    support_url: *const A_u_char,
    search_keywords: *const A_u_char,
    effect_description: *const A_u_char,
) -> A_Err;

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
    ffi::log_line("aepic: EntryPointFunc called");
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
            commands: PANEL_COMMANDS,
        },
    )
}

/// `PluginDataEntryFunction` (v1). Reports the plugin's PiPL identity to AE
/// through the host callback. `api_major`/`api_minor` only apply to `eFKT`.
///
/// # Safety
/// Called by AE during plugin discovery on a freshly `dlopen`ed image.
#[no_mangle]
pub unsafe extern "C" fn PluginDataEntryFunction(
    in_ptr: PfPluginDataPtr,
    callback: PluginDataCb1,
    _sp_basic_suite: *mut SPBasicSuite,
    _host_name: *const std::os::raw::c_char,
    _host_version: *const std::os::raw::c_char,
) -> A_Err {
    ffi::log_line("aepic: PluginDataEntryFunction called");
    callback(
        in_ptr,
        PLUGIN_NAME_Z.as_ptr(),
        PLUGIN_MATCH_NAME_Z.as_ptr(),
        PLUGIN_CATEGORY_Z.as_ptr(),
        PLUGIN_ENTRY_POINT_Z.as_ptr(),
        KIND_AEGP,
        0,
        0,
        AE_RESERVED_INFO,
    )
}

/// `PluginDataEntryFunction2` — same as v1 plus a support URL.
///
/// # Safety
/// Called by AE during plugin discovery on a freshly `dlopen`ed image.
#[no_mangle]
pub unsafe extern "C" fn PluginDataEntryFunction2(
    in_ptr: PfPluginDataPtr,
    callback: PluginDataCb2,
    _sp_basic_suite: *mut SPBasicSuite,
    _host_name: *const std::os::raw::c_char,
    _host_version: *const std::os::raw::c_char,
) -> A_Err {
    ffi::log_line("aepic: PluginDataEntryFunction2 called");
    callback(
        in_ptr,
        PLUGIN_NAME_Z.as_ptr(),
        PLUGIN_MATCH_NAME_Z.as_ptr(),
        PLUGIN_CATEGORY_Z.as_ptr(),
        PLUGIN_ENTRY_POINT_Z.as_ptr(),
        KIND_AEGP,
        0,
        0,
        AE_RESERVED_INFO,
        std::ptr::null(),
    )
}

/// `PluginDataEntryFunction3` — same as v2 plus search keywords and effect
/// description.
///
/// # Safety
/// Called by AE during plugin discovery on a freshly `dlopen`ed image.
#[no_mangle]
pub unsafe extern "C" fn PluginDataEntryFunction3(
    in_ptr: PfPluginDataPtr,
    callback: PluginDataCb3,
    _sp_basic_suite: *mut SPBasicSuite,
    _host_name: *const std::os::raw::c_char,
    _host_version: *const std::os::raw::c_char,
) -> A_Err {
    ffi::log_line("aepic: PluginDataEntryFunction3 called");
    callback(
        in_ptr,
        PLUGIN_NAME_Z.as_ptr(),
        PLUGIN_MATCH_NAME_Z.as_ptr(),
        PLUGIN_CATEGORY_Z.as_ptr(),
        PLUGIN_ENTRY_POINT_Z.as_ptr(),
        KIND_AEGP,
        0,
        0,
        AE_RESERVED_INFO,
        std::ptr::null(),
        std::ptr::null(),
        std::ptr::null(),
    )
}

/// AEGP-style entry alias matching shipping third-party AEGP plugins
/// (e.g. MochaAEAEGP exports `AEGPEntryPointFunc`); the PiPL entry point
/// names this symbol.
///
/// # Safety
/// Called by AE on the main thread with a valid `SPBasicSuite`.
#[no_mangle]
pub unsafe extern "C" fn AEGPEntryPointFunc(
    pica_basic_p: *mut SPBasicSuite,
    driver_major_version_l: A_long,
    driver_minor_version_l: A_long,
    aegp_plugin_id: AEGP_PluginID,
    global_refcon_p: *mut AEGP_GlobalRefcon,
) -> A_Err {
    EntryPointFunc(
        pica_basic_p,
        driver_major_version_l,
        driver_minor_version_l,
        aegp_plugin_id,
        global_refcon_p,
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
    // The container hands us a live view but no layout pass runs for us:
    // pin the subview to the container's bounds so it actually covers it.
    PANEL_REFCON.store(refcon_p as usize, Ordering::SeqCst);
    let view = AepicPanelView::new(mtm);
    let nsview = view.as_super();
    let bounds = container_view.bounds();
    nsview.setFrame(bounds);
    nsview.setAutoresizingMask(
        objc2_app_kit::NSAutoresizingMaskOptions::ViewWidthSizable
            | objc2_app_kit::NSAutoresizingMaskOptions::ViewHeightSizable,
    );
    nsview.setWantsLayer(true);
    if let Some(layer) = nsview.layer() {
        let color = NSColor::colorWithSRGBRed_green_blue_alpha(0.16, 0.16, 0.19, 1.0);
        layer.setBackgroundColor(Some(&color.CGColor()));
    }

    // Minimal clickable UI: one button that runs the Spike-A proof action
    // through the same AEGP path as the flyout command.
    let button = unsafe {
        NSButton::buttonWithTitle_target_action(
            ns_string!("Create Null Layer"),
            Some(view.as_super()),
            Some(sel!(createNullLayer:)),
            mtm,
        )
    };
    button.setFrame(NSRect::new(
        NSPoint::new(16.0, bounds.size.height - 44.0),
        NSSize::new(160.0, 28.0),
    ));
    nsview.addSubview(&button);

    container_view.addSubview(nsview);

    // Keep the panel reachable on every Space so it stays drivable (and
    // visible) regardless of which desktop After Effects was launched on.
    if let Some(window) = nsview.window() {
        let behavior = window.collectionBehavior()
            | objc2_app_kit::NSWindowCollectionBehavior::CanJoinAllSpaces;
        window.setCollectionBehavior(behavior);
        ffi::log_line("aepic: panel window joined all spaces");
    } else {
        ffi::log_line("aepic: panel window not yet available for space behavior");
    }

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
