use crate::DomainError;

/// Whom a book is read to. The person says so for each book; nothing guesses it
/// from the text.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Audience {
    /// Follows a story, with a picture for every few sentences.
    #[default]
    Child,
    /// About one and a half: a few words and one simple picture at a time.
    Toddler,
}

/// How a text becomes pictures for one audience.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pace {
    /// About how many words go with a picture when nobody says.
    pub usual: u32,
    /// The fewest that can be asked for.
    pub least: u32,
    /// The line breaks in the text are the author's, and a short page stays
    /// whole: see [`crate::Manuscript::by_line`].
    pub by_line: bool,
}

impl Audience {
    pub const ALL: &'static [Self] = &[Self::Child, Self::Toddler];

    /// Libraries hold these names, so they never change.
    pub fn name(self) -> &'static str {
        match self {
            Self::Child => "child",
            Self::Toddler => "toddler",
        }
    }

    pub fn parse(name: &str) -> Result<Self, DomainError> {
        let found = Self::ALL.iter().find(|a| a.name() == name);
        found
            .copied()
            .ok_or_else(|| DomainError::BadAudience(name.to_owned()))
    }

    pub fn pace(self) -> Pace {
        match self {
            Self::Child => Pace {
                usual: 40,
                least: 10,
                by_line: false,
            },
            Self::Toddler => Pace {
                usual: 8,
                least: 3,
                by_line: true,
            },
        }
    }
}
