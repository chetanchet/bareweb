//! Runtime profile: privacy-first defaults versus compatibility mode.

/// Browser runtime profile selected by `--profile privacy|compat`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RuntimeProfile {
    /// Strict privacy-first behavior (HTTPS-only, tracker blocking, JS off).
    #[default]
    Privacy,
    /// Real-web / automation compatibility (JS on, relaxed privacy blocks).
    Compat,
}

impl RuntimeProfile {
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "privacy" => Some(Self::Privacy),
            "compat" | "compatibility" => Some(Self::Compat),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Privacy => "privacy",
            Self::Compat => "compat",
        }
    }

    pub fn default_enable_js(self) -> bool {
        matches!(self, Self::Compat)
    }
}

/// Privacy-profile HTTP User-Agent.
pub const PRIVACY_USER_AGENT: &str = "BareWeb/0.1 (Minimal Privacy Browser)";

/// Compatibility-profile HTTP User-Agent for sites that reject unknown clients.
pub const COMPAT_USER_AGENT: &str =
    "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) BareWeb/0.1 Safari/537.36";
