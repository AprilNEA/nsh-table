//! Active constraints and substring matching. Reuse a folded query across rows,
//! but never change the original text used for enum and tag facet labels.

use std::borrow::Cow;

use super::{FilterDatum, FilterValue};

const SHORT: usize = 32;

impl FilterDatum {
    /// Evaluates whether this datum satisfies `filter`.
    pub fn matches(&self, filter: &FilterValue) -> bool {
        // A one-off short ASCII query need not allocate a lowercase String.
        if let FilterValue::Text(query) = filter {
            let q = query.trim();
            if q.is_empty() {
                return true;
            }
            if q.len() <= SHORT && q.is_ascii() {
                return self.matches_text(|s| {
                    if s.is_ascii() {
                        return short_match(s.as_bytes(), q.as_bytes());
                    }
                    s.to_lowercase().contains(&q.to_ascii_lowercase())
                });
            }
        }
        Constraint::new(filter).is_none_or(|constraint| constraint.matches(self))
    }

    fn matches_text(&self, test: impl Fn(&str) -> bool) -> bool {
        match self {
            Self::Text(s) | Self::Enum(s) => test(s),
            Self::Tags(tags) => tags.iter().any(|s| test(s)),
            _ => false,
        }
    }
}

/// An active filter resolved once for all rows of one evaluation.
pub(crate) enum Constraint<'a> {
    Text(TextQuery<'a>),
    Other(&'a FilterValue),
}

impl<'a> Constraint<'a> {
    pub(crate) fn new(value: &'a FilterValue) -> Option<Self> {
        match value {
            FilterValue::Text(text) => TextQuery::new(text).map(Self::Text),
            _ => value.is_active().then_some(Self::Other(value)),
        }
    }

    // A text column with no facet can give its temporary buffer to the search.
    pub(crate) fn matches_owned(&self, datum: FilterDatum) -> bool {
        match (self, datum) {
            (Self::Text(query), FilterDatum::Text(text)) => query.contains(text),
            (_, datum) => self.matches(&datum),
        }
    }

    pub(crate) fn matches(&self, datum: &FilterDatum) -> bool {
        use FilterDatum::{Enum, Number, Tags, Text, Timestamp};
        match (datum, self) {
            (_, Self::Text(query)) => datum.matches_text(|text| query.contains(text)),
            (Enum(val) | Text(val), Self::Other(FilterValue::Enum(selected))) => {
                selected.contains(val)
            }
            (Tags(tags), Self::Other(FilterValue::Enum(selected))) => {
                tags.iter().any(|t| selected.contains(t))
            }
            (Number(v), Self::Other(FilterValue::NumberRange { min, max })) => {
                !v.is_nan() && min.is_none_or(|lo| *v >= lo) && max.is_none_or(|hi| *v <= hi)
            }
            (Timestamp(ts), Self::Other(FilterValue::TimeRange { start, end })) => {
                start.is_none_or(|lo| *ts >= lo) && end.is_none_or(|hi| *ts <= hi)
            }
            _ => false,
        }
    }
}

// Only for bounded, non-empty patterns: avoid the setup cost of a full search.
fn short_match(text: &[u8], needle: &[u8]) -> bool {
    let first = needle[0].to_ascii_lowercase();
    text.windows(needle.len()).any(|part| {
        part[0].to_ascii_lowercase() == first && part[1..].eq_ignore_ascii_case(&needle[1..])
    })
}

pub(crate) struct TextQuery<'a> {
    needle: Cow<'a, str>,
    literal: bool,
}

impl<'a> TextQuery<'a> {
    pub(crate) fn new(query: &'a str) -> Option<Self> {
        let text = query.trim();
        if text.is_empty() {
            return None;
        }
        // Use whole-string lowercase for contextual Unicode mappings such as Σ.
        let needle = if text.is_ascii() && !text.bytes().any(|b| b.is_ascii_uppercase()) {
            Cow::Borrowed(text)
        } else {
            Cow::Owned(text.to_lowercase())
        };
        let literal = !needle.bytes().any(|b| b.is_ascii_alphabetic());
        Some(Self { needle, literal })
    }

    pub(crate) fn contains<'s>(&self, text: impl Into<Cow<'s, str>>) -> bool {
        let mut text = text.into();
        let needle = self.needle.as_ref();
        // A matching ASCII prefix cannot change with the Unicode suffix.
        if text.as_bytes().get(..needle.len()).is_some_and(|prefix| {
            prefix.eq_ignore_ascii_case(needle.as_bytes()) && prefix.is_ascii()
        }) {
            return true;
        }
        if !text.is_ascii() {
            return text.to_lowercase().contains(needle);
        }
        if needle.len() > text.len() {
            return false;
        }
        if self.literal {
            return text.contains(needle);
        }
        let n = needle.as_bytes();
        if text.len() <= SHORT || (matches!(text, Cow::Borrowed(_)) && n.len() <= SHORT) {
            return short_match(&text.as_bytes()[1..], n);
        }
        // Comparing all overlapping windows is quadratic for long, repetitive
        // prefixes. Lowercase owned ASCII cells in place and let str search.
        if let Cow::Borrowed(s) = text {
            return borrowed_ascii(s, needle);
        }
        text.to_mut().make_ascii_lowercase();
        text.contains(needle)
    }

    // The first query is mandatory. Only check the global one if it passes.
    pub(crate) fn match_both(&self, global: &Self, mut text: String) -> (bool, bool) {
        if self.needle == global.needle {
            let hit = self.contains(text);
            return (hit, hit);
        }
        if text.is_ascii() {
            text.make_ascii_lowercase();
        } else {
            text = text.to_lowercase();
        }
        let passes = text.contains(self.needle.as_ref());
        (passes, passes && text.contains(global.needle.as_ref()))
    }
}

// Don't copy a huge borrowed facet or datum to look for a much shorter key.
// Adjacent blocks share needle.len() - 1 bytes, covering every possible start.
fn borrowed_ascii(text: &str, needle: &str) -> bool {
    let block = needle.len().saturating_mul(2).max(4096).min(text.len());
    let mut scratch = String::with_capacity(block);
    (0..=text.len() - needle.len())
        .step_by(block - needle.len() + 1)
        .any(|start| {
            let chunk = &text[start..];
            scratch.clear();
            scratch.push_str(&chunk[..block.min(chunk.len())]);
            scratch.make_ascii_lowercase();
            scratch.contains(needle)
        })
}
