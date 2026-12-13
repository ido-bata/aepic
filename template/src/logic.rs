//! Pure helpers — no AE, no UI. Unit tests live at the bottom and run
//! under `aepic test --unit` without After Effects.

/// Falls back to `"Null"` for blank layer names.
pub fn layer_name_or_default(name: &str) -> &str {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        "Null"
    } else {
        trimmed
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
}
