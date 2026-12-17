//! Who can draw and who can think, and the choice a person saved.

use std::path::{Path, PathBuf};

use domain::Provider;
use files::ChoiceFile;
use https::Service;
use ports::driven::{ChoiceStore, PortError, PortResult, SavedChoices};

/// Something a person picks by name.
pub trait Choice: Copy + 'static {
    /// In the order to show them.
    const ALL: &'static [Self];
    /// The short name that is typed and saved. Never change one.
    fn name(self) -> &'static str;
    /// What to call it in a sentence.
    fn called(self) -> &'static str;
    /// Who is paid for its work. None if it is free.
    fn paid(self) -> Option<Paid>;

    fn find(name: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|c| c.name() == name)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PainterChoice {
    /// Placeholder pictures, in a library of their own.
    Pretend,
    Gemini,
    Xai,
}

impl Choice for PainterChoice {
    const ALL: &'static [Self] = &[Self::Pretend, Self::Gemini, Self::Xai];

    fn name(self) -> &'static str {
        match self {
            Self::Pretend => "pretend",
            Self::Gemini => "gemini",
            Self::Xai => "xai",
        }
    }

    fn called(self) -> &'static str {
        match self {
            Self::Pretend => "the pretend painter (placeholder cards)",
            Self::Gemini => "Google's Nano Banana 3",
            Self::Xai => "xAI's Grok Imagine 2.0",
        }
    }

    fn paid(self) -> Option<Paid> {
        match self {
            Self::Pretend => None,
            Self::Gemini => Some(Paid::Gemini),
            Self::Xai => Some(Paid::Xai),
        }
    }
}

/// Who reads a text and plans its pictures. Chosen apart from who draws, so the
/// two can come from different providers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThinkerChoice {
    /// Only counts words.
    Pretend,
    Gemini,
    Anthropic,
    Xai,
}

impl Choice for ThinkerChoice {
    const ALL: &'static [Self] = &[Self::Pretend, Self::Gemini, Self::Anthropic, Self::Xai];

    fn name(self) -> &'static str {
        match self {
            Self::Pretend => "pretend",
            Self::Gemini => "gemini",
            Self::Anthropic => "anthropic",
            Self::Xai => "xai",
        }
    }

    fn called(self) -> &'static str {
        match self {
            Self::Pretend => "the pretend thinker (only counts words)",
            Self::Gemini => "Google's Gemini 4 Hydrogen",
            Self::Anthropic => "Anthropic's Claude Opus 5.5",
            Self::Xai => "xAI's Grok 4.7",
        }
    }

    fn paid(self) -> Option<Paid> {
        match self {
            Self::Pretend => None,
            Self::Gemini => Some(Paid::Gemini),
            Self::Anthropic => Some(Paid::Anthropic),
            Self::Xai => Some(Paid::Xai),
        }
    }
}

/// Who can be paid, and so needs a key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Paid {
    Gemini,
    Anthropic,
    Xai,
}

impl Paid {
    pub(crate) fn service(self) -> &'static Service {
        match self {
            Self::Gemini => &gemini::GOOGLE,
            Self::Anthropic => &anthropic::ANTHROPIC,
            Self::Xai => &xai::XAI,
        }
    }

    pub fn provider(self) -> Provider {
        self.service().provider()
    }
}

impl Choice for Paid {
    const ALL: &'static [Self] = &[Self::Gemini, Self::Anthropic, Self::Xai];

    fn name(self) -> &'static str {
        self.service().id
    }

    fn called(self) -> &'static str {
        self.service().product
    }

    fn paid(self) -> Option<Paid> {
        Some(self)
    }
}

/// Nobody is ever assumed: without a painter the real library opens but nothing
/// can be drawn, and without a thinker everything works but the agent.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Chosen {
    pub painter: Option<PainterChoice>,
    pub thinker: Option<ThinkerChoice>,
}

impl Chosen {
    /// Whether the two go together.
    pub(crate) fn check(self) -> PortResult<()> {
        let free_plan = self.thinker == Some(ThinkerChoice::Pretend);
        if free_plan && self.painter.is_some_and(|p| p.paid().is_some()) {
            let why = "a pretend plan is not worth real pictures: use the pretend painter, or \
                       another thinker";
            return Err(PortError::new("choosing who works", why));
        }
        Ok(())
    }
}

/// The choice that a person saved in the library's home. It stands apart from
/// [`crate::App`], because an app needs it before it can start one. Saving is no
/// yes to a price, and nothing uses it unless an app hands it to
/// [`crate::start`].
pub struct Settings {
    path: PathBuf,
    store: ChoiceFile,
}

impl Settings {
    /// `home` is the one of [`crate::Config`]. Pretend pictures have the same
    /// settings, or a saved pretend painter could not be found again.
    pub fn of(home: &Path) -> Self {
        let path = home.join("settings.toml");
        let store = ChoiceFile::new(path.clone());
        Self { path, store }
    }

    pub fn load(&self) -> PortResult<Chosen> {
        let saved = self.store.load()?;
        Ok(Chosen {
            painter: self.known(saved.painter, "painter")?,
            thinker: self.known(saved.thinker, "thinker")?,
        })
    }

    pub fn save(&self, chosen: Chosen) -> PortResult<()> {
        chosen.check()?;
        self.store.save(&SavedChoices {
            painter: chosen.painter.map(|c| c.name().to_owned()),
            thinker: chosen.thinker.map(|c| c.name().to_owned()),
        })
    }

    /// Never falls back to another one, which may cost more or have another library.
    fn known<T: Choice>(&self, name: Option<String>, what: &str) -> PortResult<Option<T>> {
        let Some(name) = name else { return Ok(None) };
        let found = T::find(&name).ok_or_else(|| {
            let path = self.path.display();
            let why = format!("there is no {what} called {name:?}. Correct or delete {path}");
            PortError::new("reading your saved choice", why)
        })?;
        Ok(Some(found))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_choice_can_be_saved_and_read_back() {
        let dir = tempfile::tempdir().unwrap();
        let settings = Settings::of(dir.path());
        assert_eq!(settings.load().unwrap(), Chosen::default());
        let some = |p: PainterChoice, t: ThinkerChoice| Chosen {
            painter: Some(p),
            thinker: Some(t),
        };
        for painter in PainterChoice::ALL {
            for thinker in ThinkerChoice::ALL {
                let chosen = some(*painter, *thinker);
                let before = settings.load().unwrap();
                let free_plan = thinker.paid().is_none() && painter.paid().is_some();
                assert_eq!(settings.save(chosen).is_err(), free_plan, "{chosen:?}");
                let now = if free_plan { before } else { chosen };
                assert_eq!(settings.load().unwrap(), now);
            }
        }
    }

    #[test]
    fn an_unknown_name_is_an_error_and_not_nobody() {
        let dir = tempfile::tempdir().unwrap();
        let settings = Settings::of(dir.path());
        // Claude makes no pictures.
        for text in ["painter = \"anthropic\"", "thinker = \"Gemini\""] {
            std::fs::write(dir.path().join("settings.toml"), text).unwrap();
            let error = settings.load().unwrap_err().to_string();
            assert!(error.contains("there is no "), "{error}");
            assert!(error.contains("settings.toml"), "{error}");
        }
    }
}
