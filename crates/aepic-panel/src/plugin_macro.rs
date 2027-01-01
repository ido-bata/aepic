//! `plugin!` — generates the entire AEGP plugin registration surface.
//!
//! A generated plugin's `lib.rs` should contain only its modules and one
//! `aepic_panel::plugin!` invocation. The macro emits:
//!
//! * `PluginDataEntryFunction{,2,3}` discovery exports
//! * `EntryPointFunc` / `AEGPEntryPointFunc` (suite acquisition, menu
//!   command, hooks, `PluginState`)
//! * the `AEGP_CreatePanelHook` that embeds the CPUI app in AE's
//!   `NSView` container, plus the `AEGP_PanelFunctions1` table
//!
//! ```ignore
//! aepic_panel::plugin! {
//!     app: ui::PanelApp,
//!     name_z: PLUGIN_NAME_Z,
//!     match_name_z: PLUGIN_MATCH_NAME_Z,
//!     match_name: PLUGIN_MATCH_NAME,
//!     title: PANEL_TITLE,
//!     width: PANEL_DEFAULT_WIDTH,
//!     height: PANEL_DEFAULT_HEIGHT,
//!     commands: &[],
//!     panel_view: generated::panel_view,
//! }
//! ```
//!
//! `app` must be a type constructible as `<app>::new(refcon)` where
//! `refcon: AEGP_GlobalRefcon`, implementing `cpui::App`. The `*_z`
//! arguments are NUL-terminated `&'static [u8]` constants (UTF-8).
//! `commands` is a `&'static [aepic_core::plugin::PanelCommand]`.
//! `panel_view` is the module path holding the `define_panel_view!`
//! expansion (generated `src/generated/panel_view.rs`); its
//! `install_panel` hosts the CPUI view and its unique ObjC class name
//! keeps co-installed aepic plugins from colliding (issue #167).
//! An optional `init: path::to::fn` adds a `PluginContext` init callback.

/// See module docs.
#[macro_export]
macro_rules! plugin {
    (
        app: $app:path,
        name_z: $name_z:expr,
        match_name_z: $match_z:expr,
        match_name: $match_name:expr,
        title: $title:expr,
        width: $width:expr,
        height: $height:expr,
        commands: $commands:expr,
        panel_view: $($pv:ident)::+
        $(, init: $init:expr)?
        $(, theme: ($initial:path, $prepare:path))?
        $(,)?
    ) => {
        $crate::plugin!(@inner
            app: $app,
            name_z: $name_z,
            match_name_z: $match_z,
            match_name: $match_name,
            title: $title,
            width: $width,
            height: $height,
            commands: $commands,
            panel_view: $($pv)::+,
            $(init: $init,)?
            $(theme: ($initial, $prepare),)?
        );
    };
    (@inner
        app: $app:path,
        name_z: $name_z:expr,
        match_name_z: $match_z:expr,
        match_name: $match_name:expr,
        title: $title:expr,
        width: $width:expr,
        height: $height:expr,
        commands: $commands:expr,
        panel_view: $($pv:ident)::+
        $(, init: $init:expr)?
        $(, theme: ($initial:path, $prepare:path))?
        $(,)?
    ) => {
        const PLUGIN_CATEGORY_Z: &[u8] = b"General Plugin\0";
        const PLUGIN_ENTRY_POINT_Z: &[u8] = b"AEGPEntryPointFunc\0";

        const KIND_AEGP: aepic_sys::A_long = 0x4145_6778;
        const AE_RESERVED_INFO: aepic_sys::A_long = 8;

        type PfPluginDataPtr = *mut std::ffi::c_void;

        type PluginDataCb1 = unsafe extern "C" fn(
            in_ptr: PfPluginDataPtr,
            name: *const aepic_sys::A_u_char,
            match_name: *const aepic_sys::A_u_char,
            category: *const aepic_sys::A_u_char,
            entry_point: *const aepic_sys::A_u_char,
            kind: aepic_sys::A_long,
            api_major: aepic_sys::A_long,
            api_minor: aepic_sys::A_long,
            reserved_info: aepic_sys::A_long,
        ) -> aepic_sys::A_Err;

        type PluginDataCb2 = unsafe extern "C" fn(
            in_ptr: PfPluginDataPtr,
            name: *const aepic_sys::A_u_char,
            match_name: *const aepic_sys::A_u_char,
            category: *const aepic_sys::A_u_char,
            entry_point: *const aepic_sys::A_u_char,
            kind: aepic_sys::A_long,
            api_major: aepic_sys::A_long,
            api_minor: aepic_sys::A_long,
            reserved_info: aepic_sys::A_long,
            support_url: *const aepic_sys::A_u_char,
        ) -> aepic_sys::A_Err;

        type PluginDataCb3 = unsafe extern "C" fn(
            in_ptr: PfPluginDataPtr,
            name: *const aepic_sys::A_u_char,
            match_name: *const aepic_sys::A_u_char,
            category: *const aepic_sys::A_u_char,
            entry_point: *const aepic_sys::A_u_char,
            kind: aepic_sys::A_long,
            api_major: aepic_sys::A_long,
            api_minor: aepic_sys::A_long,
            reserved_info: aepic_sys::A_long,
            support_url: *const aepic_sys::A_u_char,
            search_keywords: *const aepic_sys::A_u_char,
            effect_description: *const aepic_sys::A_u_char,
        ) -> aepic_sys::A_Err;

        /// Plugin entry point named by the PiPL resource.
        ///
        /// # Safety
        /// Called by After Effects on the main thread with a valid
        /// `SPBasicSuite`.
        #[no_mangle]
        pub unsafe extern "C" fn EntryPointFunc(
            pica_basic_p: *mut aepic_sys::SPBasicSuite,
            driver_major_version_l: aepic_sys::A_long,
            driver_minor_version_l: aepic_sys::A_long,
            aegp_plugin_id: aepic_sys::AEGP_PluginID,
            global_refcon_p: *mut aepic_sys::AEGP_GlobalRefcon,
        ) -> aepic_sys::A_Err {
            // E2E builds auto-show the panel so `aepic test --e2e` needs
            // no GUI automation. Dev-only: release plugins never compile
            // this in. The e2e protocol poll rides the dispatch idle hook
            // via `PanelSpec::on_idle` — AEGP allows only one idle hook
            // per plugin, and a second registration fails verification.
            #[cfg(feature = "e2e")]
            let on_idle = Some($crate::harness::poll as fn());
            #[cfg(not(feature = "e2e"))]
            let on_idle = None;
            let err = aepic_core::plugin::entry_point(
                pica_basic_p,
                driver_major_version_l,
                driver_minor_version_l,
                aegp_plugin_id,
                global_refcon_p,
                aepic_core::plugin::PanelSpec {
                    name: $title,
                    match_name: $match_name,
                    create_panel_hook: Some(create_panel_hook),
                    create_panel_refcon: std::ptr::null_mut(),
                    paint_background: true,
                    commands: $commands,
                    init: $crate::plugin!(@init $($init)?),
                    on_idle,
                },
            );
            #[cfg(feature = "e2e")]
            if err == 0 && !global_refcon_p.is_null() && !(*global_refcon_p).is_null() {
                let state = unsafe {
                    aepic_core::plugin::PluginState::from_global_refcon(*global_refcon_p)
                };
                // `AEGP_ToggleVisibility` keys on the AEGP match name.
                let _ = state.ae().toggle_panel($match_name);
            }
            err
        }

        /// `PluginDataEntryFunction` discovery exports — AE 2027 reads
        /// PiPL data through these instead of the bundle `.rsrc`.
        #[no_mangle]
        pub unsafe extern "C" fn PluginDataEntryFunction(
            in_ptr: PfPluginDataPtr,
            callback: PluginDataCb1,
            _sp_basic_suite: *mut aepic_sys::SPBasicSuite,
            _host_name: *const std::os::raw::c_char,
            _host_version: *const std::os::raw::c_char,
        ) -> aepic_sys::A_Err {
            callback(
                in_ptr,
                $name_z.as_ptr(),
                $match_z.as_ptr(),
                PLUGIN_CATEGORY_Z.as_ptr(),
                PLUGIN_ENTRY_POINT_Z.as_ptr(),
                KIND_AEGP,
                0,
                0,
                AE_RESERVED_INFO,
            )
        }

        #[no_mangle]
        pub unsafe extern "C" fn PluginDataEntryFunction2(
            in_ptr: PfPluginDataPtr,
            callback: PluginDataCb2,
            _sp_basic_suite: *mut aepic_sys::SPBasicSuite,
            _host_name: *const std::os::raw::c_char,
            _host_version: *const std::os::raw::c_char,
        ) -> aepic_sys::A_Err {
            callback(
                in_ptr,
                $name_z.as_ptr(),
                $match_z.as_ptr(),
                PLUGIN_CATEGORY_Z.as_ptr(),
                PLUGIN_ENTRY_POINT_Z.as_ptr(),
                KIND_AEGP,
                0,
                0,
                AE_RESERVED_INFO,
                std::ptr::null(),
            )
        }

        #[no_mangle]
        pub unsafe extern "C" fn PluginDataEntryFunction3(
            in_ptr: PfPluginDataPtr,
            callback: PluginDataCb3,
            _sp_basic_suite: *mut aepic_sys::SPBasicSuite,
            _host_name: *const std::os::raw::c_char,
            _host_version: *const std::os::raw::c_char,
        ) -> aepic_sys::A_Err {
            callback(
                in_ptr,
                $name_z.as_ptr(),
                $match_z.as_ptr(),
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

        /// AEGP-style entry alias (shipping AEGP convention; the PiPL
        /// names it).
        ///
        /// # Safety
        /// Called by AE on the main thread with a valid `SPBasicSuite`.
        #[no_mangle]
        pub unsafe extern "C" fn AEGPEntryPointFunc(
            pica_basic_p: *mut aepic_sys::SPBasicSuite,
            driver_major_version_l: aepic_sys::A_long,
            driver_minor_version_l: aepic_sys::A_long,
            aegp_plugin_id: aepic_sys::AEGP_PluginID,
            global_refcon_p: *mut aepic_sys::AEGP_GlobalRefcon,
        ) -> aepic_sys::A_Err {
            EntryPointFunc(
                pica_basic_p,
                driver_major_version_l,
                driver_minor_version_l,
                aegp_plugin_id,
                global_refcon_p,
            )
        }

        /// `AEGP_CreatePanelHook`: installs the CPUI-backed panel view.
        ///
        /// # Safety
        /// Called by AE on the main thread. `container` is a live
        /// `NSView*`.
        #[allow(non_snake_case)]
        unsafe extern "C" fn create_panel_hook(
            _plugin_refcon_p: aepic_sys::AEGP_GlobalRefcon,
            refcon_p: aepic_sys::AEGP_CreatePanelRefcon,
            container: aepic_sys::AEGP_PlatformViewRef,
            _panel_h: aepic_sys::AEGP_PanelH,
            out_function_table: *mut aepic_sys::AEGP_PanelFunctions1,
            out_refcon: *mut aepic_sys::AEGP_PanelRefcon,
        ) -> aepic_sys::A_Err {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                create_panel_hook_inner(refcon_p, container, out_function_table, out_refcon)
            }));
            match result {
                Ok(Ok(())) => 0,
                Ok(Err(e)) => {
                    aepic_core::ffi::log_error("create panel hook", &e);
                    if e.code != 0 {
                        e.code
                    } else {
                        -1
                    }
                }
                Err(_) => {
                    aepic_core::ffi::log_line("aepic: create panel hook panicked");
                    -1
                }
            }
        }

        fn create_panel_hook_inner(
            refcon_p: aepic_sys::AEGP_CreatePanelRefcon,
            container: aepic_sys::AEGP_PlatformViewRef,
            out_function_table: *mut aepic_sys::AEGP_PanelFunctions1,
            out_refcon: *mut aepic_sys::AEGP_PanelRefcon,
        ) -> aepic_core::Result<()> {
            use $crate::objc2::MainThreadMarker;
            use $crate::objc2_app_kit::NSView;

            if container.is_null() {
                return Err(aepic_core::AeError::local("null panel container"));
            }
            // `AEGP_PlatformViewRef` is `NSView*` on 64-bit macOS.
            let container_view: &NSView = unsafe { &*(container as *mut NSView) };
            let mtm = MainThreadMarker::new()
                .ok_or_else(|| aepic_core::AeError::local("create panel hook off main thread"))?;

            let bounds = container_view.bounds();
            let (width, height) = (
                if bounds.size.width > 0.0 {
                    bounds.size.width as f32
                } else {
                    $width as f32
                },
                if bounds.size.height > 0.0 {
                    bounds.size.height as f32
                } else {
                    $height as f32
                },
            );

            let refcon = refcon_p as aepic_sys::AEGP_GlobalRefcon;
            let backend = match $crate::plugin!(@host
                $app,
                refcon,
                width,
                height
                $(, $initial, $prepare)?
            ) {
                Ok(host) => Box::new(host)
                    as Box<dyn $crate::panel_view::PanelBackend>,
                Err(e) => {
                    aepic_core::ffi::log_error(
                        "cpui host init",
                        &aepic_core::AeError::local(e.to_string()),
                    );
                    return Err(aepic_core::AeError::local("cpui host init failed"));
                }
            };
            $($pv)::+::install_panel(container_view, mtm, backend);

            if out_function_table.is_null() || out_refcon.is_null() {
                return Err(aepic_core::AeError::local("null panel out-params"));
            }
            unsafe {
                let table = &mut *out_function_table;
                table.GetSnapSizes = Some(get_snap_sizes);
                table.PopulateFlyout = Some(populate_flyout);
                table.DoFlyoutCommand = Some(do_flyout_command);
                *out_refcon = refcon_p as aepic_sys::AEGP_PanelRefcon;
            }
            aepic_core::ffi::log_line("aepic: panel created");
            Ok(())
        }

        #[allow(non_snake_case)]
        unsafe extern "C" fn get_snap_sizes(
            _refcon: aepic_sys::AEGP_PanelRefcon,
            snap_sizes: *mut aepic_sys::A_LPoint,
            num_sizes_p: *mut aepic_sys::A_long,
        ) -> aepic_sys::A_Err {
            if snap_sizes.is_null() || num_sizes_p.is_null() {
                return -1;
            }
            unsafe {
                *snap_sizes = aepic_sys::A_LPoint {
                    x: $width as i32,
                    y: $height as i32,
                };
                *num_sizes_p = 1;
            }
            0
        }

        #[allow(non_snake_case)]
        unsafe extern "C" fn populate_flyout(
            _refcon: aepic_sys::AEGP_PanelRefcon,
            _items_p: *mut aepic_sys::AEGP_FlyoutMenuItem,
            in_out_num_items_p: *mut aepic_sys::A_long,
        ) -> aepic_sys::A_Err {
            if in_out_num_items_p.is_null() {
                return -1;
            }
            unsafe { *in_out_num_items_p = 0 };
            0
        }

        #[allow(non_snake_case)]
        unsafe extern "C" fn do_flyout_command(
            _refcon: aepic_sys::AEGP_PanelRefcon,
            _command_id: aepic_sys::AEGP_FlyoutMenuCmdID,
        ) -> aepic_sys::A_Err {
            0
        }
    };
    (@init $init:expr) => {
        Some($init)
    };
    (@init) => {
        None
    };
    (@host $app:path, $refcon:expr, $width:expr, $height:expr) => {
        $crate::cpui_host::CpuiHost::new(<$app>::new($refcon), $width, $height, 1.0)
    };
    (@host $app:path, $refcon:expr, $width:expr, $height:expr, $initial:path, $prepare:path) => {{
        let state = unsafe { aepic_core::plugin::PluginState::from_global_refcon($refcon) };
        let alive = state.lifetime_check();
        let app = <$app>::new($refcon);
        let initial = $initial(&app);
        $crate::cpui_host::CpuiHost::new_themed(app, $width, $height, 1.0, initial, move |app| {
            alive().then(|| $prepare(app))
        })
    }};
}
