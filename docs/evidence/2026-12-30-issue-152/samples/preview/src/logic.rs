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
/// user-configurable preferences, so the number is the stable identifier.
pub fn label_name(id: LabelId) -> String {
    if id == LabelId::NO_LABEL {
        "None".to_string()
    } else {
        id.raw().to_string()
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
