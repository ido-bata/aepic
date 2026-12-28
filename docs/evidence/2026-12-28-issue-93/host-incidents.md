# Host incidents during #93 real-machine session (2026-12-28)

Three separate host-level events were observed. They are recorded
distinctly because conflating them would misattribute product defects.

## 1. AXPress menu hang (AE-side, workaround known)

Pressing AE menu items through the accessibility `AXPress` action hung
After Effects (`accessibilityPerformAction` deadlock on the main
thread). AppleScript/System Events menu access was therefore abandoned
in favor of real HID-level clicks for menu operations. Read-only AX
tree queries remained safe and were used for state observation.

Classification: host/AE accessibility-path defect triggered by the
driver route, not an aepic code path. aepic panels do not install AX
menu handlers.

## 2. SIGTERM -> crash reporter (expected AE behavior)

Quitting AE via `SIGTERM` (e.g. `kill`) launches AE's crash-reporter
flow on next launch, which surfaced a recovery dialog. Clean quits go
through `osascript -e 'tell application "Adobe After Effects 2026" to
quit'` (Apple Events quit), which exits without the reporter. The
earlier session's "AE crashed" observation coincided with a SIGTERM,
so it is consistent with reporter-on-quit rather than a spontaneous
plugin crash. No aepic frame appears in the reporter path.

## 3. Display output loss (undetermined, host-level)

Uniform ~30-gray framebuffer with online/asleep=0 display and disabled
brightness control (see `display-state.md`). Survived process restarts,
Space switches, HID input, and full plugin removal. Software recovery
attempts exhausted; physical backlight check or reboot is the remaining
route. Classified as undetermined host fault — NOT proven related to
AE, the plugin, or WindowServer compositor state beyond the brightness
control observation.

## Product-side defects found in the same window (fixed on branch 93)

- `ui()`-context AEGP reads returned "no project is open" -> poller
  thread via `AeContext` (`template/src/ui.rs`).
- e2e trigger drained by both idle hook and NSTimer -> commands split:
  timer marks ready only, commands run in idle hook
  (`aepic-panel/src/{harness,panel_view}.rs`).
