/*
 * Minimal stand-in for <Cocoa/Cocoa.h> used only by the aepic-sys bindgen
 * step. The After Effects SDK panel header includes the Cocoa umbrella
 * solely to typedef `NSView*` as `AEGP_PlatformViewRef` on 64-bit macOS.
 * Pulling in the real AppKit headers makes bindgen parse the entire
 * Objective-C framework surface for no benefit, so we shadow the umbrella
 * with an incomplete type. The real NSView is recovered in aepic-panel
 * via pointer casts against objc2-app-kit.
 */
#ifndef AEPIC_COCOA_STUB_H
#define AEPIC_COCOA_STUB_H

struct AEGP_NSView;
typedef struct AEGP_NSView NSView;

#endif /* AEPIC_COCOA_STUB_H */
