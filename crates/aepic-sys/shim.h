/*
 * aepic-sys shim header.
 *
 * Minimal C declarations for the After Effects AEGP FFI surface that
 * aepic-core / aepic-panel consume. This header is used ONLY when no local
 * AE SDK is resolvable, so that SDK-less environments (CI, contributors)
 * can still `cargo build --workspace` and run SDK-independent checks.
 *
 * The canonical definitions live in the After Effects SDK headers
 * (AE_GeneralPlug.h, AE_GeneralPlugPanels.h, SP/*). Field order and
 * signatures below mirror the frozen suite versions we acquire; when the
 * real SDK is present, bindgen runs against the real headers instead and
 * this file is not used.
 *
 * Suite structs contain only function pointers. Fields we call carry their
 * real prototypes; fields we do not call yet are declared with a `(void)`
 * prototype solely to preserve layout. Keep names aligned with the SDK so
 * future call sites port without renames.
 */

#ifndef AEPIC_SHIM_H
#define AEPIC_SHIM_H

#include <stddef.h>
#include <stdint.h>

typedef int32_t A_long;
typedef int32_t A_Err;
typedef int32_t SPErr;
typedef uint8_t SPBoolean;
typedef uint8_t A_Boolean;
typedef uint8_t A_u_char;
typedef char A_char;
typedef uint16_t A_UTF16Char;
typedef char A_LegacyEnumType;
typedef int16_t AEGP_ItemType;
enum
{
    AEGP_ItemType_NONE = 0,
    AEGP_ItemType_FOLDER = 1,
    AEGP_ItemType_COMP = 2,
    AEGP_ItemType_SOLID_defunct = 3,
    AEGP_ItemType_FOOTAGE = 4,
    AEGP_ItemType_NUM_TYPES1 = 5
};

typedef int32_t AEGP_PluginID;
typedef uint32_t AEGP_HookPriority;
typedef A_long AEGP_Command;
typedef A_LegacyEnumType AEGP_WindowType;
typedef A_LegacyEnumType AEGP_MenuID;

/* AEGP_MenuID values (AEGP_Menu_* in AE_GeneralPlug.h). */
enum
{
    AEGP_Menu_NONE = 0,
    AEGP_Menu_APPLE = 1,
    AEGP_Menu_FILE = 2,
    AEGP_Menu_EDIT = 3,
    AEGP_Menu_COMPOSITION = 4,
    AEGP_Menu_LAYER = 5,
    AEGP_Menu_EFFECT = 6,
    AEGP_Menu_WINDOW = 7,
    AEGP_Menu_FLOATERS = 8,
    AEGP_Menu_KF_ASSIST = 9,
    AEGP_Menu_IMPORT = 10,
    AEGP_Menu_SAVE_FRAME_AS = 11,
    AEGP_Menu_PREFS = 12,
    AEGP_Menu_EXPORT = 13,
    AEGP_Menu_ANIMATION = 14,
    AEGP_Menu_PURGE = 15,
    AEGP_Menu_NEW = 16
};

#define AEGP_MENU_INSERT_SORTED (-2)
#define AEGP_MENU_INSERT_AT_BOTTOM (-1)
#define AEGP_MENU_INSERT_AT_TOP 0

typedef struct
{
    A_long value;
    uint32_t scale;
} A_Time;

typedef struct
{
    A_long x, y;
} A_LPoint;

/* Opaque handles (incomplete types; AE owns the storage). */
struct _AEGP_GlobalRefcon;
typedef struct _AEGP_GlobalRefcon *AEGP_GlobalRefcon;
struct _AEGP_CommandRefcon;
typedef struct _AEGP_CommandRefcon *AEGP_CommandRefcon;
struct _AEGP_UpdateMenuRefcon;
typedef struct _AEGP_UpdateMenuRefcon *AEGP_UpdateMenuRefcon;
struct _AEGP_IdleRefcon;
typedef struct _AEGP_IdleRefcon *AEGP_IdleRefcon;
struct _AEGP_DeathRefcon;
typedef struct _AEGP_DeathRefcon *AEGP_DeathRefcon;
struct _AEGP_CreatePanelRefcon;
typedef struct _AEGP_CreatePanelRefcon *AEGP_CreatePanelRefcon;
struct _AEGP_PanelRefcon;
typedef struct _AEGP_PanelRefcon *AEGP_PanelRefcon;
struct _AEGP_PanelH;
typedef struct _AEGP_PanelH *AEGP_PanelH;
struct _AEGP_Item;
typedef struct _AEGP_Item **AEGP_ItemH;
struct _AEGP_Comp;
typedef struct _AEGP_Comp **AEGP_CompH;
struct _AEGP_Layer;
typedef struct _AEGP_Layer **AEGP_LayerH;
struct _AEGP_Project;
typedef struct _AEGP_Project **AEGP_ProjectH;

/* 64-bit macOS: the panel container is an NSView*. Kept opaque so the shim
 * needs no Objective-C headers; aepic-panel casts to the real NSView. The
 * tag name mirrors cocoa_stub/Cocoa/Cocoa.h so both binding sources produce
 * the same Rust types. */
struct AEGP_NSView;
typedef struct AEGP_NSView NSView;
typedef NSView *AEGP_PlatformViewRef;

/* ------------------------------------------------------------------ */
/* SPBasicSuite: suite acquisition.                                    */
/* ------------------------------------------------------------------ */

typedef struct SPBasicSuite
{
    SPErr (*AcquireSuite)(const char *name, int32_t version, const void **suite);
    SPErr (*ReleaseSuite)(const char *name, int32_t version);
    SPBoolean (*IsEqual)(const char *token1, const char *token2);
    SPErr (*AllocateBlock)(size_t size, void **block);
    SPErr (*FreeBlock)(void *block);
    SPErr (*ReallocateBlock)(void *block, size_t newSize, void **newblock);
    SPErr (*Undefined)(void);
} SPBasicSuite;

/* ------------------------------------------------------------------ */
/* Hook callback typedefs                                              */
/* ------------------------------------------------------------------ */

typedef A_Err (*AEGP_CommandHook)(
        AEGP_GlobalRefcon plugin_refconP,
        AEGP_CommandRefcon refconP,
        AEGP_Command command,
        AEGP_HookPriority hook_priority,
        A_Boolean already_handledB,
        A_Boolean *handledPB);

typedef A_Err (*AEGP_UpdateMenuHook)(
        AEGP_GlobalRefcon plugin_refconP,
        AEGP_UpdateMenuRefcon refconP,
        AEGP_WindowType active_window);

typedef A_Err (*AEGP_IdleHook)(
        AEGP_GlobalRefcon plugin_refconP,
        AEGP_IdleRefcon refconP,
        A_long *max_sleepPL);

typedef A_Err (*AEGP_DeathHook)(
        AEGP_GlobalRefcon plugin_refconP,
        AEGP_DeathRefcon refconP);

typedef A_long AEGP_FlyoutMenuCmdID;
typedef A_long AEGP_FlyoutMenuMarkType;
typedef A_long AEGP_FlyoutMenuIndent;

typedef struct
{
    AEGP_FlyoutMenuIndent indent;
    AEGP_FlyoutMenuMarkType type;
    A_Boolean enabledB;
    AEGP_FlyoutMenuCmdID cmdID;
    const A_u_char *utf8NameZ;
} AEGP_FlyoutMenuItem;

/* AEGP_PanelFunctions1: required by the panel suite; AE calls these. */
typedef struct AEGP_PanelFunctions1
{
    A_Err (*GetSnapSizes)(AEGP_PanelRefcon refcon, A_LPoint *snapSizes, A_long *numSizesP);
    A_Err (*PopulateFlyout)(AEGP_PanelRefcon refcon, AEGP_FlyoutMenuItem *itemsP, A_long *in_out_numItemsP);
    A_Err (*DoFlyoutCommand)(AEGP_PanelRefcon refcon, AEGP_FlyoutMenuCmdID commandID);
} AEGP_PanelFunctions1;

typedef A_Err (*AEGP_CreatePanelHook)(
        AEGP_GlobalRefcon plugin_refconP,
        AEGP_CreatePanelRefcon refconP,
        AEGP_PlatformViewRef container,
        AEGP_PanelH panelH,
        AEGP_PanelFunctions1 *outFunctionTable,
        AEGP_PanelRefcon *outRefcon);

/* ------------------------------------------------------------------ */
/* Suite function tables (frozen versions; field order is ABI).        */
/* ------------------------------------------------------------------ */

/* kAEGPRegisterSuite / kAEGPRegisterSuiteVersion5 == 6 */
typedef struct AEGP_RegisterSuite5
{
    A_Err (*AEGP_RegisterCommandHook)(
            AEGP_PluginID aegp_plugin_id,
            AEGP_HookPriority hook_priority,
            AEGP_Command command,
            AEGP_CommandHook command_hook_func,
            AEGP_CommandRefcon refconP);
    A_Err (*AEGP_RegisterUpdateMenuHook)(
            AEGP_PluginID plugin_id,
            AEGP_UpdateMenuHook update_menu_hook_func,
            AEGP_UpdateMenuRefcon refconP);
    A_Err (*AEGP_RegisterDeathHook)(AEGP_PluginID, AEGP_DeathHook, AEGP_DeathRefcon);
    A_Err (*AEGP_RegisterVersionHook)(AEGP_PluginID, void *, void *);
    A_Err (*AEGP_RegisterAboutStringHook)(AEGP_PluginID, void *, void *);
    A_Err (*AEGP_RegisterAboutHook)(AEGP_PluginID, void *, void *);
    A_Err (*AEGP_RegisterArtisan)(void);
    A_Err (*AEGP_RegisterIO)(void);
    A_Err (*AEGP_RegisterIdleHook)(AEGP_PluginID, AEGP_IdleHook, AEGP_IdleRefcon);
    A_Err (*AEGP_RegisterTracker)(void);
    A_Err (*AEGP_RegisterInteractiveArtisan)(void);
    A_Err (*AEGP_RegisterPresetLocalizationString)(const A_char *, const A_char *);
} AEGP_RegisterSuite5;

/* kAEGPCommandSuite / kAEGPCommandSuiteVersion1 == 1 */
typedef struct AEGP_CommandSuite1
{
    A_Err (*AEGP_GetUniqueCommand)(AEGP_Command *unique_commandP);
    A_Err (*AEGP_InsertMenuCommand)(
            AEGP_Command command,
            const A_char *nameZ,
            AEGP_MenuID menu_id,
            A_long after_itemL);
    A_Err (*AEGP_RemoveMenuCommand)(AEGP_Command command);
    A_Err (*AEGP_SetMenuCommandName)(AEGP_Command command, const A_char *nameZ);
    A_Err (*AEGP_EnableCommand)(AEGP_Command command);
    A_Err (*AEGP_DisableCommand)(AEGP_Command command);
    A_Err (*AEGP_CheckMarkMenuCommand)(AEGP_Command command, A_Boolean checkB);
    A_Err (*AEGP_DoCommand)(AEGP_Command command);
} AEGP_CommandSuite1;

/* kAEGPPanelSuite / kAEGPPanelSuiteVersion1 == 1 */
typedef struct AEGP_PanelSuite1
{
    A_Err (*AEGP_RegisterCreatePanelHook)(
            AEGP_PluginID in_plugin_id,
            const A_u_char *in_utf8_match_nameZ,
            AEGP_CreatePanelHook in_update_menu_hook_func,
            AEGP_CreatePanelRefcon in_refconP,
            A_Boolean in_paint_backgroundB);
    A_Err (*AEGP_UnRegisterCreatePanelHook)(const A_u_char *in_utf8_match_nameZ);
    A_Err (*AEGP_SetTitle)(AEGP_PanelH in_panelH, const A_u_char *in_utf8_nameZ);
    A_Err (*AEGP_ToggleVisibility)(const A_u_char *in_utf8_match_nameZ);
    A_Err (*AEGP_IsShown)(
            const A_u_char *in_utf8_match_nameZ,
            A_Boolean *out_tab_is_shownB,
            A_Boolean *out_panel_is_frontmostB);
} AEGP_PanelSuite1;

/* kAEGPItemSuite / kAEGPItemSuiteVersion9 == 14 (frozen AE 14.1).
 * Layout is preserved through AEGP_GetItemType (field 6); later fields are
 * unused by aepic today. */
typedef struct AEGP_ItemSuite9
{
    A_Err (*AEGP_GetFirstProjItem)(AEGP_ProjectH projectH, AEGP_ItemH *itemPH);
    A_Err (*AEGP_GetNextProjItem)(AEGP_ProjectH projectH, AEGP_ItemH itemH, AEGP_ItemH *next_itemPH);
    A_Err (*AEGP_GetActiveItem)(AEGP_ItemH *itemPH);
    A_Err (*AEGP_IsItemSelected)(AEGP_ItemH itemH, A_Boolean *selectedPB);
    A_Err (*AEGP_SelectItem)(AEGP_ItemH itemH, A_Boolean selectB, A_Boolean deselect_othersB);
    A_Err (*AEGP_GetItemType)(AEGP_ItemH itemH, AEGP_ItemType *item_typeP);
} AEGP_ItemSuite9;

/* kAEGPCompSuite / kAEGPCompSuiteVersion13 == 27 (frozen AE 26.3).
 * Layout is preserved through AEGP_GetMostRecentlyUsedComp (field 39);
 * later fields are unused by aepic today. */
typedef struct AEGP_CompSuite13
{
    A_Err (*AEGP_GetCompFromItem)(AEGP_ItemH itemH, AEGP_CompH *compPH);
    A_Err (*f2)(void);
    A_Err (*f3)(void);
    A_Err (*f4)(void);
    A_Err (*f5)(void);
    A_Err (*f6)(void);
    A_Err (*f7)(void);
    A_Err (*f8)(void);
    A_Err (*f9)(void);
    A_Err (*f10)(void);
    A_Err (*f11)(void);
    A_Err (*f12)(void);
    A_Err (*f13)(void);
    A_Err (*f14)(void);
    A_Err (*f15)(void);
    A_Err (*f16)(void);
    A_Err (*f17)(void);
    A_Err (*f18)(void);
    A_Err (*f19)(void);
    A_Err (*f20)(void);
    A_Err (*f21)(void);
    A_Err (*f22)(void);
    A_Err (*f23)(void);
    A_Err (*f24)(void);
    A_Err (*f25)(void);
    A_Err (*f26)(void);
    A_Err (*f27)(void);
    A_Err (*f28)(void);
    A_Err (*f29)(void);
    A_Err (*f30)(void);
    A_Err (*f31)(void);
    A_Err (*AEGP_CreateNullInComp)(
            const A_UTF16Char *utf_nameZ,
            AEGP_CompH parent_compH,
            const A_Time *durationPT0,
            AEGP_LayerH *new_null_solidPH);
    A_Err (*f33)(void);
    A_Err (*f34)(void);
    A_Err (*f35)(void);
    A_Err (*f36)(void);
    A_Err (*f37)(void);
    A_Err (*f38)(void);
    A_Err (*AEGP_GetMostRecentlyUsedComp)(AEGP_CompH *compPH);
} AEGP_CompSuite13;

/* kAEGPUtilitySuite / kAEGPUtilitySuiteVersion6 == 13 (frozen AE 12.0).
 * Layout preserved through AEGP_CauseIdleRoutinesToBeCalled (field 24);
 * later fields are unused by aepic today. */
typedef struct AEGP_UtilitySuite6
{
    A_Err (*f1)(void);
    A_Err (*f2)(void);
    A_Err (*f3)(void);
    A_Err (*f4)(void);
    A_Err (*f5)(void);
    A_Err (*f6)(void);
    A_Err (*f7)(void);
    A_Err (*AEGP_StartUndoGroup)(const A_char *nameZ);
    A_Err (*AEGP_EndUndoGroup)(void);
    A_Err (*f10)(void);
    A_Err (*f11)(void);
    A_Err (*f12)(void);
    A_Err (*f13)(void);
    A_Err (*f14)(void);
    A_Err (*f15)(void);
    A_Err (*f16)(void);
    A_Err (*f17)(void);
    A_Err (*f18)(void);
    A_Err (*f19)(void);
    A_Err (*f20)(void);
    A_Err (*f21)(void);
    A_Err (*f22)(void);
    A_Err (*f23)(void);
    A_Err (*AEGP_CauseIdleRoutinesToBeCalled)(void);
} AEGP_UtilitySuite6;

#endif /* AEPIC_SHIM_H */
