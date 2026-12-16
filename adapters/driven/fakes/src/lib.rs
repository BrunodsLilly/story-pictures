//! Stand-ins for every driven port. They cost nothing and need no key.

mod memory;
mod painter;
mod pretend_thinker;
mod thinker;

pub use memory::{MemoryKeys, MemoryLibrary, MemoryPictures};
pub use painter::PretendPainter;
pub use pretend_thinker::PretendThinker;
pub use thinker::{Line, ScriptedThinker};

use domain::{Image, ImageFormat, SizeLimit};
use ports::driven::{Booklet, BookletRenderer, PortError, PortResult, Shrinker};

/// Renders a booklet as plain lines, for tests.
pub struct PlainRenderer;

impl PlainRenderer {
    fn render(name: &str, booklet: &Booklet) -> PortResult<String> {
        let mut out = format!("{name}: {} {}\n", booklet.title, booklet.session);
        for page in &booklet.pages {
            let size = page.picture.bytes.len();
            out.push_str(&format!("{} {}, {size} bytes", page.number, page.cue));
            if !page.words.is_empty() {
                out.push_str(&format!(", {} blocks of words", page.words.len()));
            }
            out.push('\n');
        }
        Ok(out)
    }
}

impl BookletRenderer for PlainRenderer {
    fn print(&self, booklet: &Booklet) -> PortResult<String> {
        Self::render("print", booklet)
    }

    fn screen(&self, booklet: &Booklet) -> PortResult<String> {
        Self::render("screen", booklet)
    }
}

/// Cuts off the bytes that are too many. Says it cannot open a picture that
/// holds the word `broken`.
pub struct CuttingShrinker;

impl Shrinker for CuttingShrinker {
    fn shrink(&self, image: &Image, limit: SizeLimit) -> PortResult<Option<Image>> {
        if image.bytes.windows(6).any(|w| w == b"broken") {
            return Err(PortError::new("making a picture smaller", "it is broken"));
        }
        let too_big = image.format != ImageFormat::Svg && image.bytes.len() > limit.bytes;
        Ok(too_big.then(|| Image {
            format: image.format,
            bytes: image.bytes[..limit.bytes].to_vec(),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_library_meets_the_contract() {
        ports::contract::library(&MemoryLibrary::default());
    }

    #[test]
    fn memory_keys_meet_the_contract() {
        ports::contract::key_store(&MemoryKeys::default());
    }

    #[test]
    fn memory_pictures_meet_the_contract() {
        ports::contract::picture_store(&MemoryPictures::default());
    }
}
