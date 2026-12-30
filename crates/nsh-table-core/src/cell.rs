//! Semantic cell values, display presets, and single-line text normalization.

use std::borrow::Cow;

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
    /// Blank fields and their separator are omitted.
    pub fn full_single_line(&self) -> String {
        display_line(
            Cow::Borrowed(&self.text),
            self.secondary.as_deref().map(Cow::Borrowed),
        )
    }

    /// Like [`Self::full_single_line`], consuming the cell to reuse an already
    /// normalized field. Useful for temporary cells returned by an accessor.
    pub fn into_single_line(self) -> String {
        display_line(Cow::Owned(self.text), self.secondary.map(Cow::Owned))
    }
}

/// Trims the text and replaces each internal run of Unicode whitespace with one space.
/// This includes tabs, vertical tabs, non-breaking spaces and Unicode line separators.
/// Non-whitespace characters (including zero-width spaces) are preserved.
pub fn flatten_single_line(input: &str) -> String {
    single_field(Cow::Borrowed(input))
}

#[inline]
fn display_line(primary: Cow<'_, str>, secondary: Option<Cow<'_, str>>) -> String {
    let Some(secondary) = secondary else {
        return single_field(primary);
    };
    let suffix = secondary.trim();
    if suffix.is_empty() {
        return single_field(primary);
    }
    let prefix = primary.trim();
    if prefix.is_empty() {
        return single_field(secondary);
    }
    const SEPARATOR: &str = " · ";
    let primary = Field::new(prefix);
    let secondary = Field::new(suffix);
    let mut line = String::with_capacity(
        primary.capacity_hint() + SEPARATOR.len() + secondary.capacity_hint(),
    );
    primary.append_to(&mut line);
    line.push_str(SEPARATOR);
    secondary.append_to(&mut line);
    line
}

#[inline]
fn single_field(input: Cow<'_, str>) -> String {
    if input.is_empty() {
        return String::new();
    }
    let field = Field::new(input.trim());
    if field.tail.is_empty() {
        return if field.clean.len() == input.len() {
            input.into_owned()
        } else {
            field.clean.to_owned()
        };
    }
    let mut out = String::with_capacity(field.capacity_hint());
    field.append_to(&mut out);
    out
}

// A trimmed field split at the first run that needs replacing. Do not
// re-split a whole label just because it ends with a wrapped suffix.
struct Field<'a> {
    clean: &'a str,
    tail: &'a str,
}

impl<'a> Field<'a> {
    #[inline]
    fn new(text: &'a str) -> Self {
        if text.len() >= 16 && definitely_clean(text) {
            return Self {
                clean: text,
                tail: "",
            };
        }
        let mut space = false;
        for (i, c) in text.char_indices() {
            if c.is_whitespace() && (c != ' ' || space) {
                let (clean, rest) = text.split_at(i - usize::from(space));
                return Self {
                    clean,
                    tail: rest.trim_start(),
                };
            }
            space = c == ' ';
        }
        Self {
            clean: text,
            tail: "",
        }
    }

    fn capacity_hint(&self) -> usize {
        // The unexamined tail could consist almost entirely of whitespace.
        self.clean.len() + usize::from(!self.tail.is_empty()) + self.tail.len().min(256)
    }

    fn append_to(&self, out: &mut String) {
        out.push_str(self.clean);
        for word in self.tail.split_whitespace() {
            out.push(' ');
            out.push_str(word);
        }
    }
}

// The first character is nonblank. Check adjacent bytes in parallel for
// ASCII runs and UTF-8 prefixes of non-ASCII White_Space. False positives
// (e.g. punctuation) go through char::is_whitespace above. The integration
// test enumerates the toolchain's whitespace set to guard this shortcut.
fn definitely_clean(text: &str) -> bool {
    const fn prefix(c: char) -> u16 {
        let mut bytes = [0; 4];
        c.encode_utf8(&mut bytes);
        u16::from_be_bytes([bytes[0], bytes[1]])
    }
    const NEXT_LINE: u16 = prefix('\u{0085}');
    const NBSP: u16 = prefix('\u{00a0}');
    const OGHAM: u16 = prefix('\u{1680}');
    const SPACES: u16 = prefix('\u{2000}'); // includes U+2028, U+2029 and U+202F
    const MATH: u16 = prefix('\u{205f}');
    const IDEOGRAPHIC: u16 = prefix('\u{3000}');

    !text.as_bytes().windows(2).fold(false, |dirty, pair| {
        let code = u16::from_be_bytes([pair[0], pair[1]]);
        dirty
            | matches!(pair[1], b'\t'..=b'\r')
            | (code == u16::from_be_bytes(*b"  "))
            | (code == NEXT_LINE)
            | (code == NBSP)
            | (code == OGHAM)
            | (code == SPACES)
            | (code == MATH)
            | (code == IDEOGRAPHIC)
    })
}
