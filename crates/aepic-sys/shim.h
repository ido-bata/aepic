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
typedef uint32_t A_u_long;
typedef double A_FpLong;
typedef int16_t A_short;
typedef uint16_t A_u_short;

/* SDK-less stand-ins for the appearance methods used by aepic-core. */
enum {
    PF_App_Color_TEXT = 2,
    PF_App_Color_LABEL_0 = 57,
    PF_App_Color_LABEL_1,
    PF_App_Color_LABEL_2,
    PF_App_Color_LABEL_3,
    PF_App_Color_LABEL_4,
    PF_App_Color_LABEL_5,
    PF_App_Color_LABEL_6,
    PF_App_Color_LABEL_7,
    PF_App_Color_LABEL_8,
    PF_App_Color_LABEL_9,
    PF_App_Color_LABEL_10,
    PF_App_Color_LABEL_11,
    PF_App_Color_LABEL_12,
    PF_App_Color_LABEL_13,
    PF_App_Color_LABEL_14,
    PF_App_Color_LABEL_15,
    PF_App_Color_LABEL_16,
    PF_App_Color_PANEL_BACKGROUND = 1000
};
enum { PF_FontStyle_APP = 6 };
typedef A_short PF_App_ColorType;
typedef A_LegacyEnumType PF_FontStyleSheet;
typedef struct PF_App_Color { A_u_short red, green, blue; } PF_App_Color;
typedef struct PF_FontName { A_char font_nameAC[256]; } PF_FontName;
typedef struct PFAppSuite4 {
    A_Err (*PF_AppGetBgColor)(PF_App_Color *);
    A_Err (*PF_AppGetColor)(PF_App_ColorType, PF_App_Color *);
    A_Err (*PF_GetPersonalInfo)(void);
    A_Err (*PF_GetFontStyleSheet)(PF_FontStyleSheet, PF_FontName *, A_short *, A_short *, A_short *);
} PFAppSuite4;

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
typedef void *AEGP_MemHandle;
typedef unsigned long AEGP_MemSize;
typedef int32_t AEGP_MemFlag;

enum
{
    AEGP_MemFlag_NONE = 0x0,
    AEGP_MemFlag_CLEAR = 0x01,
    AEGP_MemFlag_QUIET = 0x02
};
typedef int32_t AEGP_GetPathTypes;

enum
{
    AEGP_HP_BeforeAE = 0x1,
    AEGP_HP_AfterAE = 0x2
};
typedef unsigned long AEGP_HookPriority;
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
    A_u_long scale;
} A_Time;

typedef struct
{
    A_long num;
    A_u_long den;
} A_Ratio;

typedef struct
{
    A_FpLong x, y;
} A_FloatPoint;

typedef struct
{
    A_FpLong x, y, z;
} A_FloatPoint3;

typedef struct
{
    A_FpLong left, top, right, bottom;
} A_FloatRect;

typedef struct
{
    A_FpLong alphaF, redF, greenF, blueF;
} AEGP_ColorVal;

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
struct _AEGPp_Stream;
typedef struct _AEGPp_Stream **AEGP_StreamRefH;
struct _AEGP_Collection2;
typedef struct _AEGP_Collection2 **AEGP_Collection2H;
struct _AEGP_MarkerVal;
typedef struct _AEGP_MarkerVal *AEGP_MarkerValP;
struct _AEGP_MaskOutlineVal;
typedef struct _AEGP_MaskOutlineVal *AEGP_MaskOutlineValH;
struct _AEGP_TextDocument;
typedef struct _AEGP_TextDocument *AEGP_TextDocumentH;

typedef A_long AEGP_KeyframeIndex;
typedef A_long AEGP_KeyframeFlags;
enum
{
    AEGP_KeyframeFlag_TEMPORAL_CONTINUOUS = 1,
    AEGP_KeyframeFlag_TEMPORAL_AUTOBEZIER = 2
};
typedef struct
{
    A_FpLong speedF;
    A_FpLong influenceF;
} AEGP_KeyframeEase;
typedef A_long AEGP_LayerStream;
typedef A_long AEGP_StreamType;
typedef A_long AEGP_StreamFlags;
typedef A_long AEGP_KeyframeInterpolationType;
typedef A_long AEGP_KeyInterpolationMask;
typedef A_long AEGP_LayerFlags;
typedef A_long AEGP_ObjectType;
typedef A_char AEGP_LabelID;
typedef A_long AEGP_LayerIDVal;
typedef A_long AEGP_MaskIDVal;
typedef A_long AEGP_ItemFlags;
typedef A_short AEGP_LTimeMode;

/* AEGP_LayerStream values (order is ABI; aliases mirror the SDK). */
enum
{
    AEGP_LayerStream_NONE = -1,
    AEGP_LayerStream_ANCHORPOINT,
    AEGP_LayerStream_POSITION,
    AEGP_LayerStream_SCALE,
    AEGP_LayerStream_ROTATION,
    AEGP_LayerStream_ROTATE_Z = AEGP_LayerStream_ROTATION,
    AEGP_LayerStream_OPACITY,
    AEGP_LayerStream_AUDIO,
    AEGP_LayerStream_MARKER,
    AEGP_LayerStream_TIME_REMAP,
    AEGP_LayerStream_ROTATE_X,
    AEGP_LayerStream_ROTATE_Y,
    AEGP_LayerStream_ORIENTATION,
    AEGP_LayerStream_ZOOM,
    AEGP_LayerStream_DEPTH_OF_FIELD,
    AEGP_LayerStream_FOCUS_DISTANCE,
    AEGP_LayerStream_APERTURE,
    AEGP_LayerStream_BLUR_LEVEL,
    AEGP_LayerStream_INTENSITY,
    AEGP_LayerStream_COLOR,
    AEGP_LayerStream_CONE_ANGLE,
    AEGP_LayerStream_CONE_FEATHER,
    AEGP_LayerStream_SHADOW_DARKNESS,
    AEGP_LayerStream_SHADOW_DIFFUSION,
    AEGP_LayerStream_ACCEPTS_SHADOWS,
    AEGP_LayerStream_ACCEPTS_LIGHTS,
    AEGP_LayerStream_AMBIENT_COEFF,
    AEGP_LayerStream_DIFFUSE_COEFF,
    AEGP_LayerStream_SPECULAR_INTENSITY,
    AEGP_LayerStream_SPECULAR_SHININESS,
    AEGP_LayerStream_CASTS_SHADOWS,
    AEGP_LayerStream_LIGHT_TRANSMISSION,
    AEGP_LayerStream_METAL,
    AEGP_LayerStream_SOURCE_TEXT,
    AEGP_LayerStream_IRIS_SHAPE,
    AEGP_LayerStream_IRIS_ROTATION,
    AEGP_LayerStream_IRIS_ROUNDNESS,
    AEGP_LayerStream_IRIS_ASPECT_RATIO,
    AEGP_LayerStream_IRIS_DIFFRACTION_FRINGE,
    AEGP_LayerStream_IRIS_HIGHLIGHT_GAIN,
    AEGP_LayerStream_IRIS_HIGHLIGHT_THRESHOLD,
    AEGP_LayerStream_IRIS_HIGHLIGHT_SATURATION,
    AEGP_LayerStream_LIGHT_FALLOFF_TYPE,
    AEGP_LayerStream_LIGHT_FALLOFF_START,
    AEGP_LayerStream_LIGHT_FALLOFF_DISTANCE,
    AEGP_LayerStream_REFLECTION_INTENSITY,
    AEGP_LayerStream_REFLECTION_SHARPNESS,
    AEGP_LayerStream_REFLECTION_ROLLOFF,
    AEGP_LayerStream_TRANSPARENCY_COEFF,
    AEGP_LayerStream_TRANSPARENCY_ROLLOFF,
    AEGP_LayerStream_INDEX_OF_REFRACTION,
    AEGP_LayerStream_EXTRUSION_BEVEL_STYLE,
    AEGP_LayerStream_EXTRUSION_BEVEL_DIRECTION,
    AEGP_LayerStream_EXTRUSION_BEVEL_DEPTH,
    AEGP_LayerStream_EXTRUSION_HOLE_BEVEL_DEPTH,
    AEGP_LayerStream_EXTRUSION_DEPTH,
    AEGP_LayerStream_PLANE_CURVATURE,
    AEGP_LayerStream_PLANE_SUBDIVISION,
    AEGP_LayerStream_LIGHT_BACKGROUND_VISIBLE,
    AEGP_LayerStream_LIGHT_BACKGROUND_OPACITY,
    AEGP_LayerStream_LIGHT_BACKGROUND_BLUR,
    AEGP_LayerStream_SHADOW_COLOR,
    AEGP_LayerStream_NUMTYPES
};

enum
{
    AEGP_StreamType_NO_DATA,
    AEGP_StreamType_ThreeD_SPATIAL,
    AEGP_StreamType_ThreeD,
    AEGP_StreamType_TwoD_SPATIAL,
    AEGP_StreamType_TwoD,
    AEGP_StreamType_OneD,
    AEGP_StreamType_COLOR,
    AEGP_StreamType_ARB,
    AEGP_StreamType_MARKER,
    AEGP_StreamType_LAYER_ID,
    AEGP_StreamType_MASK_ID,
    AEGP_StreamType_MASK,
    AEGP_StreamType_TEXT_DOCUMENT
};

enum
{
    AEGP_LTimeMode_LayerTime,
    AEGP_LTimeMode_CompTime
};

enum
{
    AEGP_LayerFlag_NONE = 0x00000000,
    AEGP_LayerFlag_VIDEO_ACTIVE = 0x00000001,
    AEGP_LayerFlag_AUDIO_ACTIVE = 0x00000002,
    AEGP_LayerFlag_EFFECTS_ACTIVE = 0x00000004,
    AEGP_LayerFlag_MOTION_BLUR = 0x00000008,
    AEGP_LayerFlag_FRAME_BLENDING = 0x00000010,
    AEGP_LayerFlag_LOCKED = 0x00000020,
    AEGP_LayerFlag_SHY = 0x00000040,
    AEGP_LayerFlag_COLLAPSE = 0x00000080,
    AEGP_LayerFlag_AUTO_ORIENT_ROTATION = 0x00000100,
    AEGP_LayerFlag_ADJUSTMENT_LAYER = 0x00000200,
    AEGP_LayerFlag_TIME_REMAPPING = 0x00000400,
    AEGP_LayerFlag_LAYER_IS_3D = 0x00000800,
    AEGP_LayerFlag_LOOK_AT_CAMERA = 0x00001000,
    AEGP_LayerFlag_LOOK_AT_POI = 0x00002000
};

enum
{
    AEGP_Label_NONE = -1, /* undefined sentinel value */
    AEGP_Label_NO_LABEL = 0,
    AEGP_Label_1,
    AEGP_Label_2,
    AEGP_Label_3,
    AEGP_Label_4,
    AEGP_Label_5,
    AEGP_Label_6,
    AEGP_Label_7,
    AEGP_Label_8,
    AEGP_Label_9,
    AEGP_Label_10,
    AEGP_Label_11,
    AEGP_Label_12,
    AEGP_Label_13,
    AEGP_Label_14,
    AEGP_Label_15,
    AEGP_Label_16,

    AEGP_Label_NUMTYPES
};

enum
{
    AEGP_ObjectType_NONE = -1,
    AEGP_ObjectType_AV,
    AEGP_ObjectType_LIGHT,
    AEGP_ObjectType_CAMERA,
    AEGP_ObjectType_TEXT,
    AEGP_ObjectType_VECTOR,
    AEGP_ObjectType_3D_MODEL,
    AEGP_ObjectType_RESERVED0,
    AEGP_ObjectType_3D_PARAMETRIC_MESH,
    AEGP_ObjectType_RESERVED1,
    AEGP_ObjectType_NUM_TYPES
};

enum
{
    AEGP_StreamFlag_NONE = 0,
    AEGP_StreamFlag_HAS_MIN = 0x01,
    AEGP_StreamFlag_HAS_MAX = 0x02,
    AEGP_StreamFlag_IS_SPATIAL = 0x04
};

enum
{
    AEGP_KeyInterp_NONE = 0,
    AEGP_KeyInterp_LINEAR,
    AEGP_KeyInterp_BEZIER,
    AEGP_KeyInterp_HOLD,
    AEGP_Interp_NUM_VALUES
};

enum
{
    AEGP_KeyInterpMask_NONE = 0,
    AEGP_KeyInterpMask_LINEAR = 1 << 0,
    AEGP_KeyInterpMask_BEZIER = 1 << 1,
    AEGP_KeyInterpMask_HOLD = 1 << 2,
    AEGP_KeyInterpMask_CUSTOM = 1 << 3,
    AEGP_KeyInterpMask_ANY = 0xFFFF
};

/* 64-bit macOS: the panel container is an NSView*. Kept opaque so the shim
 * needs no Objective-C headers; aepic-panel casts to the real NSView. The
 * tag name mirrors the Cocoa stub generated by build.rs so both binding
 * sources produce the same Rust types. */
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

/* AEGP_StreamVal2 / AEGP_StreamValue2 (AE_GeneralPlug.h). */
typedef void *A_Handle;
typedef A_FpLong AEGP_OneDVal;
typedef struct
{
    A_FpLong x, y;
} AEGP_TwoDVal;
typedef struct
{
    A_FpLong x, y, z;
} AEGP_ThreeDVal;
typedef A_FpLong AEGP_FourDVal[4];
typedef A_Handle AEGP_ArbBlockVal;

typedef union
{
    AEGP_FourDVal four_d;
    AEGP_ThreeDVal three_d;
    AEGP_TwoDVal two_d;
    AEGP_OneDVal one_d;
    AEGP_ColorVal color;
    AEGP_ArbBlockVal arbH;
    AEGP_MarkerValP markerP;
    AEGP_LayerIDVal layer_id;
    AEGP_MaskIDVal mask_id;
    AEGP_MaskOutlineValH mask;
    AEGP_TextDocumentH text_documentH;
} AEGP_StreamVal2;

typedef struct
{
    AEGP_StreamRefH streamH;
    AEGP_StreamVal2 val;
} AEGP_StreamValue2;

/* AEGP_CollectionSuite2 item model (AE_GeneralPlug.h). The SDK typedefs
 * the item type to A_LegacyEnumType and declares the values as plain
 * enumerators; mirror that so SDK and shim bindings agree. */
typedef A_LegacyEnumType AEGP_CollectionItemType;
enum
{
    AEGP_CollectionItemType_NONE = 0,
    AEGP_CollectionItemType_LAYER,
    AEGP_CollectionItemType_MASK,
    AEGP_CollectionItemType_EFFECT,
    AEGP_CollectionItemType_STREAM,
    AEGP_CollectionItemType_KEYFRAME,
    AEGP_CollectionItemType_MASK_VERTEX,
    AEGP_CollectionItemType_STREAMREF,
    AEGP_CollectionItemType_END,
    AEGP_CollectionItemType_BEGIN = AEGP_CollectionItemType_LAYER
};

struct _AEGP_Effect;
typedef struct _AEGP_Effect **AEGP_EffectRefH;
struct _AEGP_Mask;
typedef struct _AEGP_Mask **AEGP_MaskRefH;
typedef A_long AEGP_EffectIndex;
typedef A_long AEGP_MaskIndex;
typedef A_long AEGP_VertexIndex;
typedef A_LegacyEnumType AEGP_StreamCollectionItemType;
enum {
    AEGP_StreamCollectionItemType_NONE = 0,
    AEGP_StreamCollectionItemType_LAYER,
    AEGP_StreamCollectionItemType_MASK,
    AEGP_StreamCollectionItemType_EFFECT,
    AEGP_StreamCollectionItemType_END
};

typedef struct
{
    AEGP_LayerH layerH;
} AEGP_LayerCollectionItem;

typedef struct
{
    AEGP_LayerH layerH;
    AEGP_MaskIndex index;
} AEGP_MaskCollectionItem;

typedef struct
{
    AEGP_LayerH layerH;
    AEGP_EffectIndex index;
} AEGP_EffectCollectionItem;

typedef struct
{
    AEGP_MaskCollectionItem mask;
    A_long mask_stream;
} AEGP_MaskStreamCollectionItem;

typedef struct
{
    AEGP_EffectCollectionItem effect;
    A_long param_index;
} AEGP_EffectStreamCollectionItem;

typedef struct
{
    AEGP_LayerH layerH;
    AEGP_LayerStream layer_stream;
} AEGP_LayerStreamCollectionItem;

typedef struct
{
    AEGP_StreamCollectionItemType type;
    union
    {
        AEGP_LayerStreamCollectionItem layer_stream;
        AEGP_MaskStreamCollectionItem mask_stream;
        AEGP_EffectStreamCollectionItem effect_stream;
    } u;
} AEGP_StreamCollectionItem;

typedef struct
{
    AEGP_MaskCollectionItem mask_sel;
    AEGP_VertexIndex index;
} AEGP_MaskVertexCollectionItem;

typedef struct
{
    AEGP_StreamCollectionItem stream_coll;
    AEGP_KeyframeIndex index;
} AEGP_KeyframeCollectionItem;

typedef struct
{
    AEGP_CollectionItemType type;
    union
    {
        AEGP_LayerCollectionItem layer;
        AEGP_MaskCollectionItem mask;
        AEGP_EffectCollectionItem effect;
        AEGP_StreamCollectionItem stream;
        AEGP_MaskVertexCollectionItem mask_vertex;
        AEGP_KeyframeCollectionItem keyframe;
    } u;
    AEGP_StreamRefH stream_refH;
} AEGP_CollectionItemV2;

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
 * All 26 fields in ABI order; fields aepic does not call are `(void)`
 * placeholders that preserve layout. */
typedef struct AEGP_ItemSuite9
{
    A_Err (*AEGP_GetFirstProjItem)(AEGP_ProjectH projectH, AEGP_ItemH *itemPH);
    A_Err (*AEGP_GetNextProjItem)(AEGP_ProjectH projectH, AEGP_ItemH itemH, AEGP_ItemH *next_itemPH);
    A_Err (*AEGP_GetActiveItem)(AEGP_ItemH *itemPH);
    A_Err (*AEGP_IsItemSelected)(AEGP_ItemH itemH, A_Boolean *selectedPB);
    A_Err (*AEGP_SelectItem)(AEGP_ItemH itemH, A_Boolean selectB, A_Boolean deselect_othersB);
    A_Err (*AEGP_GetItemType)(AEGP_ItemH itemH, AEGP_ItemType *item_typeP);
    A_Err (*f6)(void);
    A_Err (*AEGP_GetItemName)(AEGP_PluginID pluginID, AEGP_ItemH itemH, AEGP_MemHandle *unicode_namePH);
    A_Err (*AEGP_SetItemName)(AEGP_ItemH itemH, const A_UTF16Char *nameZ);
    A_Err (*AEGP_GetItemID)(AEGP_ItemH itemH, A_long *item_idPL);
    A_Err (*f10)(void);
    A_Err (*f11)(void);
    A_Err (*f12)(void);
    A_Err (*f13)(void);
    A_Err (*AEGP_GetItemDuration)(AEGP_ItemH itemH, A_Time *durationPT);
    A_Err (*f15)(void);
    A_Err (*AEGP_GetItemDimensions)(AEGP_ItemH itemH, A_long *widthPL, A_long *heightPL);
    A_Err (*f17)(void);
    A_Err (*AEGP_DeleteItem)(AEGP_ItemH itemH);
    A_Err (*f19)(void);
    A_Err (*AEGP_SetItemCurrentTime)(AEGP_ItemH itemH, const A_Time *new_timePT);
    A_Err (*f21)(void);
    A_Err (*f22)(void);
    A_Err (*f23)(void);
    A_Err (*f24)(void);
    A_Err (*f25)(void);
} AEGP_ItemSuite9;

/* kAEGPCompSuite / kAEGPCompSuiteVersion13 == 27 (frozen AE 26.3).
 * All 45 fields in ABI order. */
typedef struct AEGP_CompSuite13
{
    A_Err (*AEGP_GetCompFromItem)(AEGP_ItemH itemH, AEGP_CompH *compPH);
    A_Err (*AEGP_GetItemFromComp)(AEGP_CompH compH, AEGP_ItemH *itemPH);
    A_Err (*f2)(void);
    A_Err (*f3)(void);
    A_Err (*f4)(void);
    A_Err (*f5)(void);
    A_Err (*f6)(void);
    A_Err (*f7)(void);
    A_Err (*f8)(void);
    A_Err (*f9)(void);
    A_Err (*f10)(void);
    A_Err (*AEGP_GetCompFramerate)(AEGP_CompH compH, A_FpLong *fpsPF);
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
    A_Err (*AEGP_CreateComp)(AEGP_ItemH parent_folderH0, const A_UTF16Char *utf_nameZ,
        A_long widthL, A_long heightL, const A_Ratio *pixel_aspect_ratioPRt,
        const A_Time *durationPT, const A_Ratio *frameratePRt, AEGP_CompH *new_compPH);
    A_Err (*AEGP_GetNewCollectionFromCompSelection)(AEGP_PluginID plugin_id, AEGP_CompH compH,
        AEGP_Collection2H *collectionPH);
    A_Err (*AEGP_SetSelection)(AEGP_CompH compH, AEGP_Collection2H collectionH);
    A_Err (*f28)(void);
    A_Err (*f29)(void);
    A_Err (*AEGP_SetCompDuration)(AEGP_CompH compH, const A_Time *durationPT);
    A_Err (*AEGP_CreateNullInComp)(const A_UTF16Char *utf_nameZ, AEGP_CompH parent_compH,
        const A_Time *durationPT0, AEGP_LayerH *new_null_solidPH);
    A_Err (*f32)(void);
    A_Err (*f33)(void);
    A_Err (*f34)(void);
    A_Err (*AEGP_SetCompDimensions)(AEGP_CompH compH, A_long widthL, A_long heightL);
    A_Err (*f36)(void);
    A_Err (*f37)(void);
    A_Err (*AEGP_GetMostRecentlyUsedComp)(AEGP_CompH *compPH);
    A_Err (*f39)(void);
    A_Err (*f40)(void);
    A_Err (*f41)(void);
    A_Err (*f42)(void);
    A_Err (*f43)(void);
    A_Err (*f44)(void);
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
    A_Err (*f25)(void);
    A_Err (*f26)(void);
    A_Err (*f27)(void);
    A_Err (*AEGP_IsScriptingAvailable)(A_Boolean *outAvailablePB);
    A_Err (*AEGP_ExecuteScript)(
        AEGP_PluginID inPlugin_id,
        const A_char *inScriptZ,
        const A_Boolean platform_encodingB,
        AEGP_MemHandle *outResultPH0,
        AEGP_MemHandle *outErrorStringPH0);
    A_Err (*f30)(void);
    A_Err (*f31)(void);
    A_Err (*f32)(void);
    A_Err (*f33)(void);
} AEGP_UtilitySuite6;

/* kAEGPProjSuite / kAEGPProjSuiteVersion6 == 9 (frozen AE 10.5). */
typedef struct AEGP_ProjSuite6
{
    A_Err (*AEGP_GetNumProjects)(A_long *num_projPL);
    A_Err (*AEGP_GetProjectByIndex)(A_long proj_indexL, AEGP_ProjectH *projPH);
    A_Err (*AEGP_GetProjectName)(AEGP_ProjectH projH, A_char *nameZ);
    A_Err (*AEGP_GetProjectPath)(AEGP_ProjectH projH, AEGP_MemHandle *unicode_pathPH);
    A_Err (*AEGP_GetProjectRootFolder)(AEGP_ProjectH projH, AEGP_ItemH *root_folderPH);
    A_Err (*f5)(void);
    A_Err (*f6)(void);
    A_Err (*f7)(void);
    A_Err (*f8)(void);
    A_Err (*f9)(void);
    A_Err (*AEGP_NewProject)(AEGP_ProjectH *new_projectPH);
    A_Err (*f11)(void);
    A_Err (*f12)(void);
    A_Err (*f13)(void);
} AEGP_ProjSuite6;

/* kAEGPLayerSuite / kAEGPLayerSuiteVersion9 == 15 (frozen AE 23.0). */
typedef struct AEGP_LayerSuite9
{
    A_Err (*AEGP_GetCompNumLayers)(AEGP_CompH compH, A_long *num_layersPL);
    A_Err (*AEGP_GetCompLayerByIndex)(AEGP_CompH compH, A_long layer_indexL, AEGP_LayerH *layerPH);
    A_Err (*AEGP_GetActiveLayer)(AEGP_LayerH *layerPH);
    A_Err (*AEGP_GetLayerIndex)(AEGP_LayerH layerH, A_long *layer_indexPL);
    A_Err (*f4)(void);
    A_Err (*f5)(void);
    A_Err (*AEGP_GetLayerParentComp)(AEGP_LayerH layerH, AEGP_CompH *compPH);
    A_Err (*AEGP_GetLayerName)(AEGP_PluginID pluginID, AEGP_LayerH layerH,
        AEGP_MemHandle *utf_layer_namePH0, AEGP_MemHandle *utf_source_namePH0);
    A_Err (*f8)(void);
    A_Err (*f9)(void);
    A_Err (*AEGP_GetLayerFlags)(AEGP_LayerH layerH, AEGP_LayerFlags *layer_flagsP);
    A_Err (*AEGP_SetLayerFlag)(AEGP_LayerH layerH, AEGP_LayerFlags single_flag, A_Boolean valueB);
    A_Err (*f12)(void);
    A_Err (*f13)(void);
    A_Err (*f14)(void);
    A_Err (*AEGP_GetLayerInPoint)(AEGP_LayerH layerH, AEGP_LTimeMode time_mode, A_Time *in_pointPT);
    A_Err (*AEGP_GetLayerDuration)(AEGP_LayerH layerH, AEGP_LTimeMode time_mode, A_Time *durationPT);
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
    A_Err (*f32)(void);
    A_Err (*f33)(void);
    A_Err (*f34)(void);
    A_Err (*f35)(void);
    A_Err (*f36)(void);
    A_Err (*AEGP_GetLayerID)(AEGP_LayerH layerH, AEGP_LayerIDVal *id_valP);
    A_Err (*f38)(void);
    A_Err (*f39)(void);
    A_Err (*AEGP_SetLayerName)(AEGP_LayerH aegp_layerH, const A_UTF16Char *new_nameZ);
    A_Err (*f41)(void);
    A_Err (*f42)(void);
    A_Err (*AEGP_DeleteLayer)(AEGP_LayerH layerH);
    A_Err (*AEGP_DuplicateLayer)(AEGP_LayerH orig_layerH, AEGP_LayerH *duplicate_layerPH);
    A_Err (*AEGP_GetLayerFromLayerID)(AEGP_CompH parent_compH, AEGP_LayerIDVal id, AEGP_LayerH *layerPH);
    A_Err (*AEGP_GetLayerLabel)(AEGP_LayerH layerH, AEGP_LabelID *labelP);
    A_Err (*AEGP_SetLayerLabel)(AEGP_LayerH layerH, AEGP_LabelID label);
    A_Err (*f48)(void);
    A_Err (*f49)(void);
    A_Err (*f50)(void);
    A_Err (*f51)(void);
    A_Err (*f52)(void);
} AEGP_LayerSuite9;

/* kAEGPStreamSuite / kAEGPStreamSuiteVersion7 == 12. */
typedef struct AEGP_StreamSuite7
{
    A_Err (*f0)(void);
    A_Err (*f1)(void);
    A_Err (*f2)(void);
    A_Err (*AEGP_GetNewLayerStream)(AEGP_PluginID aegp_plugin_id, AEGP_LayerH layerH,
        AEGP_LayerStream which_stream, AEGP_StreamRefH *streamPH);
    A_Err (*f4)(void);
    A_Err (*f5)(void);
    A_Err (*f6)(void);
    A_Err (*AEGP_DisposeStream)(AEGP_StreamRefH streamH);
    A_Err (*f8)(void);
    A_Err (*f9)(void);
    A_Err (*f10)(void);
    A_Err (*f11)(void);
    A_Err (*AEGP_GetStreamType)(AEGP_StreamRefH streamH, AEGP_StreamType *stream_typeP);
    A_Err (*AEGP_GetNewStreamValue)(AEGP_PluginID aegp_plugin_id, AEGP_StreamRefH streamH,
        AEGP_LTimeMode time_mode, const A_Time *timePT, A_Boolean pre_expressionB,
        AEGP_StreamValue2 *valueP);
    A_Err (*AEGP_DisposeStreamValue)(AEGP_StreamValue2 *valueP);
    A_Err (*AEGP_SetStreamValue)(AEGP_PluginID aegp_plugin_id, AEGP_StreamRefH streamH,
        AEGP_StreamValue2 *valueP);
    A_Err (*f16)(void);
    A_Err (*f17)(void);
    A_Err (*f18)(void);
    A_Err (*f19)(void);
    A_Err (*f20)(void);
    A_Err (*AEGP_GetLayerStreamValue)(AEGP_LayerH layerH, AEGP_LayerStream which_stream,
        AEGP_LTimeMode time_mode, const A_Time *timePT, A_Boolean pre_expressionB,
        AEGP_StreamVal2 *stream_valP, AEGP_StreamType *stream_typeP0);
    A_Err (*AEGP_GetExpressionState)(AEGP_PluginID plugin, AEGP_StreamRefH stream, A_Boolean *enabled);
    A_Err (*f23)(void);
    A_Err (*AEGP_GetExpression)(AEGP_PluginID plugin, AEGP_StreamRefH stream, AEGP_MemHandle *text);
    A_Err (*f25)(void);
    A_Err (*f26)(void);
    A_Err (*AEGP_GetUniqueStreamID)(AEGP_StreamRefH stream, A_long *id);
} AEGP_StreamSuite7;

/* kAEGPKeyframeSuite / kAEGPKeyframeSuiteVersion5 == 5 (frozen AE 22.5). */
typedef struct AEGP_KeyframeSuite5
{
    A_Err (*AEGP_GetStreamNumKFs)(AEGP_StreamRefH streamH, A_long *num_kfsPL);
    A_Err (*AEGP_GetKeyframeTime)(AEGP_StreamRefH streamH, AEGP_KeyframeIndex key_index,
        AEGP_LTimeMode time_mode, A_Time *timePT);
    A_Err (*AEGP_InsertKeyframe)(AEGP_StreamRefH streamH, AEGP_LTimeMode time_mode,
        const A_Time *timePT, AEGP_KeyframeIndex *key_indexP);
    A_Err (*AEGP_DeleteKeyframe)(AEGP_StreamRefH streamH, AEGP_KeyframeIndex key_index);
    A_Err (*AEGP_GetNewKeyframeValue)(AEGP_PluginID aegp_plugin_id, AEGP_StreamRefH streamH,
        AEGP_KeyframeIndex key_index, AEGP_StreamValue2 *valueP);
    A_Err (*AEGP_SetKeyframeValue)(AEGP_StreamRefH streamH, AEGP_KeyframeIndex key_index,
        const AEGP_StreamValue2 *valueP);
    A_Err (*f6)(void);
    A_Err (*AEGP_GetStreamTemporalDimensionality)(AEGP_StreamRefH stream, A_short *dimensions);
    A_Err (*f8)(void);
    A_Err (*f9)(void);
    A_Err (*AEGP_GetKeyframeTemporalEase)(AEGP_StreamRefH stream, AEGP_KeyframeIndex index,
        A_long dimension, AEGP_KeyframeEase *incoming, AEGP_KeyframeEase *outgoing);
    A_Err (*AEGP_SetKeyframeTemporalEase)(AEGP_StreamRefH stream, AEGP_KeyframeIndex index,
        A_long dimension, const AEGP_KeyframeEase *incoming, const AEGP_KeyframeEase *outgoing);
    A_Err (*AEGP_GetKeyframeFlags)(AEGP_StreamRefH stream, AEGP_KeyframeIndex index,
        AEGP_KeyframeFlags *flags);
    A_Err (*f13)(void);
    A_Err (*AEGP_GetKeyframeInterpolation)(AEGP_StreamRefH streamH, AEGP_KeyframeIndex key_index,
        AEGP_KeyframeInterpolationType *in_interpP0, AEGP_KeyframeInterpolationType *out_interpP0);
    A_Err (*AEGP_SetKeyframeInterpolation)(AEGP_StreamRefH streamH, AEGP_KeyframeIndex key_index,
        AEGP_KeyframeInterpolationType in_interp, AEGP_KeyframeInterpolationType out_interp);
    A_Err (*f16)(void);
    A_Err (*f17)(void);
    A_Err (*f18)(void);
    A_Err (*f19)(void);
    A_Err (*f20)(void);
    A_Err (*f21)(void);
} AEGP_KeyframeSuite5;

/* kAEGPCollectionSuite / kAEGPCollectionSuiteVersion2 == 2 (frozen AE 6.5). */
typedef struct AEGP_CollectionSuite2
{
    A_Err (*AEGP_NewCollection)(AEGP_PluginID plugin_id, AEGP_Collection2H *collectionPH);
    A_Err (*AEGP_DisposeCollection)(AEGP_Collection2H collectionH);
    A_Err (*AEGP_GetCollectionNumItems)(AEGP_Collection2H collectionH, A_u_long *num_itemsPL);
    A_Err (*AEGP_GetCollectionItemByIndex)(AEGP_Collection2H collectionH, A_u_long indexL,
        AEGP_CollectionItemV2 *collection_itemP);
    A_Err (*AEGP_CollectionPushBack)(AEGP_Collection2H collectionH,
        const AEGP_CollectionItemV2 *collection_itemP);
    A_Err (*AEGP_CollectionErase)(AEGP_Collection2H collectionH, A_u_long index_firstL,
        A_u_long index_lastL);
} AEGP_CollectionSuite2;

/* kAEGPMemorySuite / kAEGPMemorySuiteVersion1 == 1 (frozen AE 5.0). */
typedef struct AEGP_MemorySuite1
{
    A_Err (*AEGP_NewMemHandle)(
        AEGP_PluginID plugin_id,
        const A_char *whatZ,
        AEGP_MemSize size,
        AEGP_MemFlag flags,
        AEGP_MemHandle *memPH);
    A_Err (*AEGP_FreeMemHandle)(AEGP_MemHandle memH);
    A_Err (*AEGP_LockMemHandle)(AEGP_MemHandle memH, void **ptr_to_ptr);
    A_Err (*AEGP_UnlockMemHandle)(AEGP_MemHandle memH);
    A_Err (*AEGP_GetMemHandleSize)(AEGP_MemHandle memH, AEGP_MemSize *sizeP);
    A_Err (*AEGP_ResizeMemHandle)(
        const A_char *whatZ,
        AEGP_MemSize new_size,
        AEGP_MemHandle memH);
} AEGP_MemorySuite1;

#endif /* AEPIC_SHIM_H */
