//! The public site: a home page, and a page for each example book with its
//! pictures beside it. It needs no library, painter or key.

use std::sync::Arc;

use ports::{
    driven::{BookLink, Showcase, ShownBook, ShownPage, SiteRenderer},
    driving::{AppResult, MakeSite, SiteFile},
};

pub struct SiteMaker {
    pub showcase: Arc<dyn Showcase>,
    pub renderer: Arc<dyn SiteRenderer>,
}

/// Every page is `index.html` in its folder. Links name it, so that the site
/// also works from the disk, where a folder does not open its `index.html`.
const PAGE: &str = "index.html";

impl MakeSite for SiteMaker {
    fn site(&self) -> AppResult<Vec<SiteFile>> {
        let text = self.showcase.text()?;
        let books = self.showcase.books()?;
        let mut files = Vec::new();
        let mut links = Vec::new();
        for book in &books {
            let mut pages = Vec::new();
            for (number, page) in (1..).zip(&book.pages) {
                let picture = format!("{number:02}.{}", page.picture.format.extension());
                files.push(SiteFile {
                    path: format!("{}/{picture}", book.slug),
                    bytes: page.picture.bytes.clone(),
                });
                pages.push(ShownPage {
                    number,
                    words: domain::words(&page.words),
                    picture,
                });
            }
            let shown = ShownBook {
                title: book.title.clone(),
                about: domain::words(&book.about),
                home: format!("../{PAGE}"),
                pages,
            };
            files.push(SiteFile {
                path: format!("{}/{PAGE}", book.slug),
                bytes: self.renderer.book(&text, &shown)?.into_bytes(),
            });
            links.push(BookLink {
                title: book.title.clone(),
                about: shown.about,
                href: format!("{}/{PAGE}", book.slug),
                cover: match shown.pages.first() {
                    Some(first) => format!("{}/{}", book.slug, first.picture),
                    None => String::new(),
                },
            });
        }
        files.insert(
            0,
            SiteFile {
                path: PAGE.to_owned(),
                bytes: self.renderer.home(&text, &links)?.into_bytes(),
            },
        );
        Ok(files)
    }
}

#[cfg(test)]
mod tests {
    use domain::{Image, Slug};
    use ports::driven::{ExampleBook, ExamplePage, PortError, PortResult, SiteSection, SiteText};

    use super::*;

    struct Shelf(Vec<ExampleBook>);

    impl Showcase for Shelf {
        fn text(&self) -> PortResult<SiteText> {
            Ok(SiteText {
                title: "Pictures".into(),
                lead: "A *lead*.".into(),
                sections: vec![SiteSection {
                    heading: "How".into(),
                    text: "So.".into(),
                }],
                credit: "Drawn.".into(),
                code: "https://example.com/code".into(),
                author_site: "https://example.com".into(),
            })
        }

        fn books(&self) -> PortResult<Vec<ExampleBook>> {
            if self.0.is_empty() {
                return Err(PortError::new("reading the books", "none"));
            }
            Ok(self.0.clone())
        }
    }

    /// Writes down what it was given.
    struct Plain;

    impl SiteRenderer for Plain {
        fn home(&self, _: &SiteText, books: &[BookLink]) -> PortResult<String> {
            let links: Vec<_> = books
                .iter()
                .map(|b| format!("{} {}", b.href, b.cover))
                .collect();
            Ok(links.join(", "))
        }

        fn book(&self, _: &SiteText, book: &ShownBook) -> PortResult<String> {
            let pages: Vec<_> = book.pages.iter().map(|p| p.picture.clone()).collect();
            Ok(format!("{} {} {}", book.title, book.home, pages.join(" ")))
        }
    }

    fn book(slug: &str, pictures: usize) -> ExampleBook {
        let jpeg = Image::from_bytes(b"\xff\xd8\xff\xe0 a picture".to_vec()).unwrap();
        ExampleBook {
            slug: Slug::parse(slug).unwrap(),
            title: slug.to_uppercase(),
            about: "About it.".into(),
            pages: (0..pictures)
                .map(|n| ExamplePage {
                    words: format!("Page {n}."),
                    picture: jpeg.clone(),
                })
                .collect(),
        }
    }

    fn site(books: Vec<ExampleBook>) -> AppResult<Vec<SiteFile>> {
        let maker = SiteMaker {
            showcase: Arc::new(Shelf(books)),
            renderer: Arc::new(Plain),
        };
        maker.site()
    }

    #[test]
    fn every_book_has_a_page_and_its_pictures_beside_it() {
        let files = site(vec![book("oz", 2), book("fox", 1)]).unwrap();
        let paths: Vec<_> = files.iter().map(|f| f.path.as_str()).collect();
        let expected = [
            "index.html",
            "oz/01.jpg",
            "oz/02.jpg",
            "oz/index.html",
            "fox/01.jpg",
            "fox/index.html",
        ];
        assert_eq!(paths, expected);
        let text = |path| {
            let file = files.iter().find(|f| f.path == path).unwrap();
            String::from_utf8(file.bytes.clone()).unwrap()
        };
        assert_eq!(
            text("index.html"),
            "oz/index.html oz/01.jpg, fox/index.html fox/01.jpg"
        );
        assert_eq!(text("oz/index.html"), "OZ ../index.html 01.jpg 02.jpg");
        assert_eq!(files[1].bytes, b"\xff\xd8\xff\xe0 a picture");
    }

    #[test]
    fn a_shelf_that_cannot_be_read_makes_no_site() {
        assert!(site(Vec::new()).is_err());
    }
}
