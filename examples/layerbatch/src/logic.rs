//! Pure helpers — unit-tested without AE.

/// Prepends `prefix` to `name`, tolerating an empty prefix.
pub fn prefixed(prefix: &str, name: &str) -> String {
    if prefix.is_empty() {
        name.to_string()
    } else {
        format!("{prefix}{name}")
    }
}

/// Opacity value for the `index`-th of `total` layers in a linear ramp
/// from 0 to `end_percent`.
pub fn ramp_value(index: usize, total: usize, end_percent: f64) -> f64 {
    if total <= 1 {
        return end_percent;
    }
    end_percent * (index as f64) / (total - 1) as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefix_prepends() {
        assert_eq!(prefixed("pre-", "Solid"), "pre-Solid");
        assert_eq!(prefixed("", "Solid"), "Solid");
    }

    #[test]
    fn ramp_is_linear() {
        assert_eq!(ramp_value(0, 3, 90.0), 0.0);
        assert_eq!(ramp_value(1, 3, 90.0), 45.0);
        assert_eq!(ramp_value(2, 3, 90.0), 90.0);
        assert_eq!(ramp_value(0, 1, 90.0), 90.0);
    }
}
