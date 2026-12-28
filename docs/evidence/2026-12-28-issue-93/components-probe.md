# Components catalog — real-AE e2e protocol probe (2026-12-28)

Drove the installed e2e build (`panel2`, template ui.rs == branch 93
`30fc7fd` plus diagnostic invokers) through the file protocol while AE
2026 ran headless (display framebuffer uniformly dark — see
`display-state.md`). All commands executed inside the AEGP idle hook
after the `poll_ready`/`poll` split; results read back via `state`.

Protocol: `$TMPDIR/aepic-e2e-com.aepic.aepic-starter-panel.trigger`,
results in `<trigger>.result`. View switched via `click` on the
published `nav_components` rect.

## Verified interactions

| Widget | Action | Observed state change |
| --- | --- | --- |
| nav | click `nav_components` / `nav_labels` | `view` labels -> components -> labels |
| checkbox | click `catalog_checkbox` center | `checked` false -> true (and back on second click) |
| counter button | click `catalog_button` | `clicks` 0 -> 1; `catalog_reset` click -> 0 |
| toggle | click row ~y260 | `toggle_on` true; second click false |
| switch | click row ~y288 | `switch_on` true; second click false |
| radio | click "Review" ~y316 | `radio` 0 -> 1 |
| select (dropdown) | click select row ~y336, then batched option click | `select` 0 -> 1 ("Comfortable") via real popup |
| text input | click `catalog_text`, `key h`, `key i` | `text_len` 0 -> 2 |
| slider | click `catalog_slider` at x=320 / x=30 | `level` 0 -> 100.0 / -> ~3.3 |
| number input | click `+` stepper region x=95..115 | `count` 1 -> 2 -> 3 -> 4 |
| tabs | click "Details" ~y535 | `tab` 0 -> 1 |
| scroll | `scroll 100 300 0 900` then `0 300`, `0 -1200` | `catalog_fit_select` rect y 1449 -> 549 -> 334 -> back; widgets remained clickable after scroll |
| fit select | click `catalog_fit_select`, batched option clicks | `fit` 0 -> 1 (Stretch) -> 2 (Cover) -> 0 (Contain) — all three modes through the real select popup |

## Notes

- Select popups require the open+option clicks to be dispatched without
  an intervening idle gap; writing both `click` lines into one trigger
  batch works reliably, separate writes let the popup close first.
- `catalog_reset` publishes a zero rect while `clicks == 0` (disabled
  state) — consistent with the catalog's disabled-state sample.
- Image fit pixel-level verification (Contain/Stretch/Cover cropping)
  is covered by `src/catalog.rs` offscreen tests; on-screen pixel diff
  awaits display recovery.
