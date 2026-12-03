//! A provider's key in memory: never printed, and wiped as it is let go.

use zeroize::Zeroize;

/// A key, as the user typed it. Its `Debug` says nothing of it, and it
/// has no `Display`: the one way to its text is [`Secret::expose`],
/// which only this crate calls, as a request goes out.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(String);

impl Secret {
    /// The key typed, its spaces trimmed; `None` for an empty one.
    pub fn new(typed: &str) -> Option<Secret> {
        let key = typed.trim();
        (!key.is_empty()).then(|| Secret(key.to_string()))
    }

    pub(crate) fn expose(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret(…)")
    }
}

impl Drop for Secret {
    fn drop(&mut self) {
        self.0.zeroize();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_says_nothing_of_itself() {
        let key = Secret::new("  sk-123  ").unwrap();
        assert_eq!(key.expose(), "sk-123");
        assert_eq!(format!("{key:?}"), "Secret(…)");
        assert_eq!(Secret::new("   "), None);
    }
}
