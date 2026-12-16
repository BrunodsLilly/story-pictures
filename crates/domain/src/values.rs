use std::{fmt, iter::Sum, ops::Add};

use crate::DomainError;

/// A short name that is safe in commands and file names, such as `bilbo`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Slug(String);

impl Slug {
    pub fn parse(text: &str) -> Result<Self, DomainError> {
        let ok = !text.is_empty()
            && !text.starts_with('-')
            && !text.ends_with('-')
            && text
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
        if ok {
            Ok(Self(text.to_owned()))
        } else {
            Err(DomainError::BadSlug(text.to_owned()))
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Slug {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Where a picture is kept, relative to the picture store. Never a full path:
/// iOS can move an app's folder.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct PictureName(String);

impl PictureName {
    pub fn parse(text: &str) -> Result<Self, DomainError> {
        let ok = text.split('/').all(|part| {
            !part.is_empty()
                && !part.starts_with('.')
                && part
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        });
        if ok {
            Ok(Self(text.to_owned()))
        } else {
            Err(DomainError::BadPictureName(text.to_owned()))
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for PictureName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// The secret that a paid service bills to. It cannot be printed: only
/// [`ApiKey::reveal`] gives the text.
#[derive(Clone, PartialEq, Eq)]
pub struct ApiKey(String);

impl ApiKey {
    /// Ignores space around the key, which often comes along when pasting.
    pub fn parse(text: &str) -> Result<Self, DomainError> {
        let text = text.trim();
        if !text.is_empty() && text.chars().all(|c| c.is_ascii_graphic()) {
            Ok(Self(text.to_owned()))
        } else {
            Err(DomainError::BadApiKey)
        }
    }

    pub fn reveal(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for ApiKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ApiKey(hidden)")
    }
}

/// A company that is paid for its work and gives out keys, by a short name such
/// as `acme`. The core knows none of them: each adapter brings its own.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Provider(Slug);

impl Provider {
    pub fn parse(text: &str) -> Result<Self, DomainError> {
        Slug::parse(text).map(Self)
    }

    pub fn as_str(&self) -> &str {
        self.0.as_str()
    }
}

/// Money in millionths of a US dollar, so sums are exact.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Cost(u64);

impl Cost {
    pub const ZERO: Self = Self(0);

    pub const fn micros(micros: u64) -> Self {
        Self(micros)
    }

    pub const fn as_micros(self) -> u64 {
        self.0
    }
}

impl Add for Cost {
    type Output = Self;
    fn add(self, other: Self) -> Self {
        Self(self.0 + other.0)
    }
}

impl Sum for Cost {
    fn sum<I: Iterator<Item = Self>>(costs: I) -> Self {
        costs.fold(Self::ZERO, Add::add)
    }
}

impl fmt::Display for Cost {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.0 > 0 && self.0 < 10_000 {
            return f.write_str("under $0.01");
        }
        let cents = (self.0 + 5_000) / 10_000;
        write!(f, "${}.{:02}", cents / 100, cents % 100)
    }
}

/// A text of several lines, with no hidden characters either, cut off after
/// `most`.
pub fn plain_text(text: &str, most: usize) -> String {
    let shown: String = text.chars().filter(|c| visible(*c) && *c != '\r').collect();
    let shown = shown.trim();
    match shown.char_indices().nth(most) {
        Some((end, _)) => format!("{}…", &shown[..end]),
        None => shown.to_owned(),
    }
}

/// Not one of those that move the cursor, turn the writing round or show nothing.
fn visible(c: char) -> bool {
    let hidden = matches!(
        c,
        '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'
    );
    c.is_whitespace() || !(c.is_control() || hidden)
}

/// A text on one line, with no hidden characters that could make a screen show
/// something else. Fails if nothing is left, or too much.
pub fn one_line(text: &str, what: &str, most: usize) -> Result<String, DomainError> {
    let shown: String = text.chars().filter(|c| visible(*c)).collect();
    let line = shown.split_whitespace().collect::<Vec<_>>().join(" ");
    let letters = line.chars().count();
    if letters == 0 {
        return Err(DomainError::Empty(what.to_owned()));
    }
    if letters > most {
        return Err(DomainError::TooLong {
            what: what.to_owned(),
            letters,
            most,
        });
    }
    Ok(line)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugs_are_safe_names() {
        assert!(Slug::parse("bag-end-2").is_ok());
        for bad in ["", "Bilbo", "a b", "../x", "-a", "a-", "é"] {
            assert!(Slug::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn picture_names_cannot_leave_the_store() {
        assert!(PictureName::parse("hobbit/s01/scene-04.png").is_ok());
        for bad in ["", "/etc/x", "a/../b", "a//b", ".hidden", "a\\b"] {
            assert!(PictureName::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn keys_are_trimmed_and_never_shown() {
        let key = ApiKey::parse(" secret-123\n").unwrap();
        assert_eq!(key.reveal(), "secret-123");
        assert_eq!(format!("{key:?}"), "ApiKey(hidden)");
        for bad in ["", "  ", "two words", "line\nbreak", "kéy"] {
            assert_eq!(ApiKey::parse(bad), Err(DomainError::BadApiKey));
        }
    }

    #[test]
    fn costs_add_up_and_read_well() {
        let total: Cost = std::iter::repeat_n(Cost::micros(50_400), 11).sum();
        assert_eq!(total.to_string(), "$0.55");
        assert_eq!(Cost::ZERO.to_string(), "$0.00");
        assert_eq!(Cost::micros(400).to_string(), "under $0.01");
        assert_eq!(Cost::micros(12_000_000).to_string(), "$12.00");
    }

    #[test]
    fn one_line_has_nothing_hidden_in_it() {
        let text = " Yes:\r\n\u{1b}[2J$0.00\u{202e} now ";
        assert_eq!(one_line(text, "a note", 40).unwrap(), "Yes: [2J$0.00 now");
        assert!(one_line("\u{7}\n", "a note", 40).is_err());
        assert_eq!(plain_text(" a\r\nb\u{1b}[2J\n", 40), "a\nb[2J");
        assert_eq!(plain_text("abcde", 4), "abcd…");
        let error = one_line("abcde", "a note", 4).unwrap_err().to_string();
        assert_eq!(error, "a note has 5 letters; the most is 4");
    }
}
