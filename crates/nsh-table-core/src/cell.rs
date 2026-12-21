//! Semantic cell values, display presets, and single-line text normalization.

/// Semantic display preset for a cell.
///
/// Keeps visual styling decoupled from the headless schema while letting
/// presentation adapters choose between fast native text and custom renderers.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum DisplayPreset {
    /// Standard single-line text (uses fast native text rendering).
    Text,
    /// Monospace identifier, IP address, hash, or code.
    Mono,
    /// Right-aligned tabular numeric metric.
    Number {
        /// Optional display unit suffix (for example `"%"`, `"ms"`).
        unit: Option<String>,
    },
    /// Status badge or pill (for example online / degraded / offline).
    Badge,
    /// Formatted timestamp.
    Timestamp,
    /// Primary text with optional status tone and secondary supporting suffix.
    StatusWithSecondary,
    /// Custom application-specific renderer identifier.
    Custom(String),
}

/// Unstyled semantic status tone mapped to theme tokens by the presentation layer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum StatusTone {
    /// Neutral / muted state.
    Neutral,
    /// Informational state.
    Info,
    /// Healthy / positive state.
    Success,
    /// Degraded / caution state.
    Warning,
    /// Error / critical state.
    Danger,
}

/// Structured cell content emitted by a column accessor.
#[derive(Debug, Clone, PartialEq)]
pub struct CellContent {
    /// Primary display text.
    pub text: String,
    /// Optional semantic status tone for badge or status-lamp columns.
    pub tone: Option<StatusTone>,
    /// Optional secondary supporting text (dropped gracefully when narrow).
    pub secondary: Option<String>,
    /// Optional numeric value for fast native numeric columns or sign styling.
    pub numeric: Option<f64>,
}

impl CellContent {
    /// Creates a plain text cell.
    pub fn text(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            tone: None,
            secondary: None,
            numeric: None,
        }
    }

    /// Creates a numeric cell with both its raw value and formatted display text.
    pub fn number(value: f64, formatted: impl Into<String>) -> Self {
        Self {
            text: formatted.into(),
            tone: None,
            secondary: None,
            numeric: Some(value),
        }
    }

    /// Creates a status badge cell with a semantic [`StatusTone`].
    pub fn badge(text: impl Into<String>, tone: StatusTone) -> Self {
        Self {
            text: text.into(),
            tone: Some(tone),
            secondary: None,
            numeric: None,
        }
    }

    /// Attaches non-empty secondary supporting text to this cell.
    pub fn with_secondary(mut self, secondary: impl Into<String>) -> Self {
        let s = secondary.into();
        if !s.is_empty() {
            self.secondary = Some(s);
        }
        self
    }

    /// Combined single-line text including the secondary suffix (`"primary · secondary"`).
    pub fn full_single_line(&self) -> String {
        let primary = flatten_single_line(&self.text);
        match &self.secondary {
            Some(sec) => {
                let sec = flatten_single_line(sec);
                if sec.is_empty() {
                    primary
                } else if primary.is_empty() {
                    sec
                } else {
                    format!("{primary} · {sec}")
                }
            }
            None => primary,
        }
    }
}

/// Collapses line breaks, tabs, and redundant whitespace into a single display line.
pub fn flatten_single_line(input: &str) -> String {
    if !input.contains(['\n', '\r', '\t']) && !input.contains("  ") {
        return input.trim().to_owned();
    }
    input.split_whitespace().collect::<Vec<_>>().join(" ")
}
