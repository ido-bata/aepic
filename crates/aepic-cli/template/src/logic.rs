//! Pure helpers — no AE, no UI. Unit tests live at the bottom and run
//! under `aepic test --unit` without After Effects.

use aepic_core::LabelId;

/// Falls back to `"Null"` for blank layer names.
pub fn layer_name_or_default(name: &str) -> &str {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        "Null"
    } else {
        trimmed
    }
}

/// Display name for a label slot: `"None"` for no-label, the slot
/// number (`"1"`..`"16"`) otherwise. AE's label names and colors are
/// user-configurable preferences that AEGP cannot read, so the number
/// is the only honest identifier.
pub fn label_name(id: LabelId) -> String {
    if id == LabelId::NO_LABEL {
        "None".to_string()
    } else {
        id.raw().to_string()
    }
}

/// Fixed reference colors (`0xRRGGBB`) for the label chips, indexed by
/// [`LabelId::raw`]. These are aepic's own palette — NOT AE's label
/// colors, which the user can reconfigure in preferences and which no
/// AEGP API exposes. The chip number is the identifier; the color only
/// separates the slots visually.
const LABEL_COLORS: [u32; 17] = [
    0x9ca3af, // None — neutral gray
    0xef4444, // 1
    0xf97316, // 2
    0xeab308, // 3
    0x84cc16, // 4
    0x10b981, // 5
    0x14b8a6, // 6
    0x06b6d4, // 7
    0x3b82f6, // 8
    0x6366f1, // 9
    0x8b5cf6, // 10
    0xd946ef, // 11
    0xec4899, // 12
    0xf43f5e, // 13
    0x78716c, // 14
    0x65a30d, // 15
    0x0d9488, // 16
];

/// Chip fill color for `id`.
pub fn label_color(id: LabelId) -> u32 {
    LABEL_COLORS[id.raw() as usize]
}

/// Chip text color (`0xRRGGBB`): near-white on saturated fills, dark on
/// the light ones, picked by simple luminance so the number stays
/// readable on every slot.
pub fn label_text_color(id: LabelId) -> u32 {
    let rgb = label_color(id);
    let r = ((rgb >> 16) & 0xff) as f32 / 255.0;
    let g = ((rgb >> 8) & 0xff) as f32 / 255.0;
    let b = (rgb & 0xff) as f32 / 255.0;
    // Rec. 601 luma; threshold tuned so pastel slots get dark text.
    if 0.299 * r + 0.587 * g + 0.114 * b > 0.62 {
        0x1f2937
    } else {
        0xf9fafb
    }
}

/// Aggregate label state across the selected layers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LabelSummary {
    /// No layers selected.
    Empty,
    /// Every selected layer carries `id`.
    Uniform(LabelId),
    /// Selected layers disagree (or a label could not be read).
    Mixed,
}

/// Fold per-layer labels into one summary for the picker highlight.
pub fn summarize_labels(labels: &[Option<LabelId>]) -> LabelSummary {
    let Some((&first, rest)) = labels.split_first() else {
        return LabelSummary::Empty;
    };
    let Some(first) = first else {
        return LabelSummary::Mixed;
    };
    if rest.iter().all(|l| *l == Some(first)) {
        LabelSummary::Uniform(first)
    } else {
        LabelSummary::Mixed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blank_names_fall_back() {
        assert_eq!(layer_name_or_default(""), "Null");
        assert_eq!(layer_name_or_default("   "), "Null");
    }

    #[test]
    fn names_are_trimmed() {
        assert_eq!(layer_name_or_default("  Hero  "), "Hero");
    }

    #[test]
    fn label_names_cover_all_slots() {
        assert_eq!(label_name(LabelId::NO_LABEL), "None");
        for id in LabelId::ALL {
            if id != LabelId::NO_LABEL {
                assert_eq!(label_name(id), id.raw().to_string());
            }
        }
    }

    #[test]
    fn palette_covers_every_slot() {
        for id in LabelId::ALL {
            let _ = label_color(id);
            let _ = label_text_color(id);
        }
    }

    #[test]
    fn summary_states() {
        assert_eq!(summarize_labels(&[]), LabelSummary::Empty);
        assert_eq!(
            summarize_labels(&[Some(LabelId::NO_LABEL), Some(LabelId::NO_LABEL)]),
            LabelSummary::Uniform(LabelId::NO_LABEL)
        );
        assert_eq!(
            summarize_labels(&[Some(LabelId::new(3).unwrap()), Some(LabelId::new(3).unwrap())]),
            LabelSummary::Uniform(LabelId::new(3).unwrap())
        );
        assert_eq!(
            summarize_labels(&[Some(LabelId::new(3).unwrap()), Some(LabelId::new(4).unwrap())]),
            LabelSummary::Mixed
        );
        assert_eq!(
            summarize_labels(&[None, Some(LabelId::NO_LABEL)]),
            LabelSummary::Mixed
        );
    }
}
