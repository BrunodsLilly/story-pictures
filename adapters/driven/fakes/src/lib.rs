//! Stand-ins for every driven port. They cost nothing and need no key.

mod memory;
mod painter;

pub use memory::{MemoryKeys, MemoryLibrary, MemoryPictures};
pub use painter::PretendPainter;

use ports::driven::{Booklet, BookletRenderer, PortResult};

/// Renders a booklet as plain lines, for tests.
pub struct PlainRenderer;

impl BookletRenderer for PlainRenderer {
    fn render(&self, booklet: &Booklet) -> PortResult<String> {
        let mut out = format!("{} {}\n", booklet.title, booklet.session);
        for page in &booklet.pages {
            out.push_str(&format!("{} {}\n", page.scene, page.cue));
        }
        Ok(out)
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
    fn memory_pictures_meet_the_contract() {
        ports::contract::picture_store(&MemoryPictures::default());
    }
}
