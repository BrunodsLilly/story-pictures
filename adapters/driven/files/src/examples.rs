//! The public site's words and example books, in a folder: `site.toml`, and a
//! folder for each book with its `book.toml` and pictures.

use std::{fs, path::PathBuf};

use domain::{Image, Slug};
use ports::driven::{
    ExampleBook, ExamplePage, PortError, PortResult, Showcase, SiteSection, SiteText,
};
use serde::Deserialize;

pub struct ExampleFolder {
    root: PathBuf,
}

impl ExampleFolder {
    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }

    fn read<T: for<'a> Deserialize<'a>>(&self, path: &str) -> PortResult<T> {
        let doing = format!("reading {}", self.root.join(path).display());
        let text =
            fs::read_to_string(self.root.join(path)).map_err(|e| PortError::new(&doing, e))?;
        toml::from_str(&text).map_err(|e| PortError::new(&doing, e))
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SiteFile {
    title: String,
    lead: String,
    credit: String,
    code: String,
    author_site: String,
    /// Folders, in the order they are shown.
    books: Vec<String>,
    #[serde(default)]
    sections: Vec<SectionFile>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SectionFile {
    heading: String,
    text: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BookFile {
    title: String,
    about: String,
    pages: Vec<PageFile>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PageFile {
    /// A file name in the book's folder.
    picture: String,
    text: String,
}

const SITE: &str = "site.toml";

impl Showcase for ExampleFolder {
    fn text(&self) -> PortResult<SiteText> {
        let file: SiteFile = self.read(SITE)?;
        Ok(SiteText {
            title: file.title,
            lead: file.lead,
            sections: file
                .sections
                .into_iter()
                .map(|s| SiteSection {
                    heading: s.heading,
                    text: s.text,
                })
                .collect(),
            credit: file.credit,
            code: file.code,
            author_site: file.author_site,
        })
    }

    fn books(&self) -> PortResult<Vec<ExampleBook>> {
        let site: SiteFile = self.read(SITE)?;
        let mut books = Vec::new();
        for name in site.books {
            let slug = Slug::parse(&name).map_err(|e| PortError::new("reading site.toml", e))?;
            let file: BookFile = self.read(&format!("{slug}/book.toml"))?;
            let mut pages = Vec::new();
            for page in file.pages {
                let path = format!("{slug}/{}", page.picture);
                let doing = format!("reading {}", self.root.join(&path).display());
                // Only a plain name, so that a book cannot reach outside its folder.
                let plain = !page.picture.is_empty()
                    && !page.picture.starts_with('.')
                    && !page.picture.contains(['/', '\\']);
                if !plain {
                    return Err(PortError::new(
                        &doing,
                        "a picture must be a file in the book's folder",
                    ));
                }
                let bytes =
                    fs::read(self.root.join(&path)).map_err(|e| PortError::new(&doing, e))?;
                let picture = Image::from_bytes(bytes)
                    .ok_or_else(|| PortError::new(&doing, "not a PNG, JPEG, WebP or SVG"))?;
                pages.push(ExamplePage {
                    words: page.text,
                    picture,
                });
            }
            books.push(ExampleBook {
                slug,
                title: file.title,
                about: file.about,
                pages,
            });
        }
        Ok(books)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SITE_TEXT: &str = "title = \"T\"\nlead = \"L\"\ncredit = \"C\"\ncode = \"https://c\"\n\
                             author_site = \"https://a\"\nbooks = [\"fox\"]\n\n\
                             [[sections]]\nheading = \"H\"\ntext = \"W\"\n";

    fn folder(book: &str) -> (tempfile::TempDir, ExampleFolder) {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join(SITE), SITE_TEXT).unwrap();
        fs::create_dir(dir.path().join("fox")).unwrap();
        fs::write(dir.path().join("fox/book.toml"), book).unwrap();
        fs::write(dir.path().join("fox/01.jpg"), b"\xff\xd8\xff\xe0 a fox").unwrap();
        fs::write(dir.path().join("secret.jpg"), b"\xff\xd8\xff\xe0 elsewhere").unwrap();
        let examples = ExampleFolder::new(dir.path().to_owned());
        (dir, examples)
    }

    fn book(picture: &str) -> String {
        format!(
            "title = \"Fox\"\nabout = \"A fox.\"\n\n[[pages]]\npicture = \"{picture}\"\ntext = \"\"\"\nHop *hop*.\"\"\"\n"
        )
    }

    #[test]
    fn the_words_and_books_are_read_in_order() {
        let (_dir, examples) = folder(&book("01.jpg"));
        let text = examples.text().unwrap();
        assert_eq!(
            (text.title.as_str(), text.sections[0].heading.as_str()),
            ("T", "H")
        );
        let books = examples.books().unwrap();
        assert_eq!(books[0].slug.to_string(), "fox");
        assert_eq!(books[0].pages[0].words, "Hop *hop*.");
        assert_eq!(books[0].pages[0].picture.bytes, b"\xff\xd8\xff\xe0 a fox");
    }

    #[test]
    fn a_picture_must_be_in_its_books_folder() {
        for picture in ["../secret.jpg", "/etc/hosts", ".hidden", ""] {
            let (_dir, examples) = folder(&book(picture));
            let error = examples.books().unwrap_err().to_string();
            assert!(error.contains("in the book's folder"), "{picture}: {error}");
        }
    }

    #[test]
    fn a_missing_picture_or_an_unknown_field_is_named() {
        let (_dir, examples) = folder(&book("02.jpg"));
        assert!(examples.books().unwrap_err().to_string().contains("02.jpg"));
        let (_dir, examples) = folder(&format!("{}cover = \"x\"\n", book("01.jpg")));
        assert!(
            examples
                .books()
                .unwrap_err()
                .to_string()
                .contains("book.toml")
        );
    }
}
