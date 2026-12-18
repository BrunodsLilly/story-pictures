//! The booklet as one web page that needs nothing else: `print` for US Letter
//! paper and `screen` for a phone or a computer. And `site`, the public pages
//! about the app.

mod print;
mod screen;
mod site;

use base64::{Engine, engine::general_purpose::STANDARD};
use domain::{Block, Line};
use ports::driven::{
    BookLink, Booklet, BookletPage, BookletRenderer, PortResult, ShownBook, SiteRenderer, SiteText,
};

pub struct HtmlRenderer;

impl BookletRenderer for HtmlRenderer {
    fn print(&self, booklet: &Booklet) -> PortResult<String> {
        Ok(print::document(booklet))
    }

    fn screen(&self, booklet: &Booklet) -> PortResult<String> {
        Ok(screen::document(booklet))
    }
}

impl SiteRenderer for HtmlRenderer {
    fn home(&self, text: &SiteText, books: &[BookLink]) -> PortResult<String> {
        Ok(site::home(text, books))
    }

    fn book(&self, text: &SiteText, book: &ShownBook) -> PortResult<String> {
        Ok(site::book(text, book))
    }
}

fn picture(page: &BookletPage) -> String {
    format!(
        "<img alt=\"Picture {}\" src=\"data:{};base64,{}\">",
        page.number,
        page.picture.format.mime(),
        STANDARD.encode(&page.picture.bytes),
    )
}

fn words(blocks: &[Block]) -> String {
    let mut out = String::from("<div class=\"words\">");
    for block in blocks {
        out.push_str(&match block {
            Block::Paragraph(text) => format!("<p>{}</p>", line(text)),
            Block::SetApart(lines) => {
                let lines: Vec<_> = lines.iter().map(line).collect();
                format!("<blockquote>{}</blockquote>", lines.join("<br>"))
            }
        });
    }
    out.push_str("</div>");
    out
}

fn line(runs: &Line) -> String {
    let runs = runs.iter().map(|run| {
        // Only a text whose line breaks are the author's has any here.
        let text = escape(&run.text).replace('\n', "<br>");
        if run.emphasis {
            format!("<em>{text}</em>")
        } else {
            text
        }
    });
    runs.collect()
}

/// When to turn the page, for a picture without its words.
fn cue(page: &BookletPage) -> String {
    format!("Turn here at: “{}”", escape(page.cue.trim()))
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use super::*;
    use domain::{Audience, Image};
    use ports::driven::ShownPage;

    /// A picture alone, one with words, and one with very many.
    fn booklet() -> Booklet {
        let page = |number, cue: &str, page, text: &str| BookletPage {
            number,
            cue: cue.into(),
            page,
            words: domain::words(text),
            picture: Image::from_bytes(b"<svg/>".to_vec()).unwrap(),
        };
        let song = "He said *<b>run</b>* & ran.\n\n> Moon,\n> \"soon\"";
        Booklet {
            title: "Fox & <Owl>".into(),
            session: 2,
            audience: Audience::Child,
            pages: vec![
                page(1, "hello <there>", Some(12), ""),
                page(2, "bye", Some(13), song),
                page(3, "the end", None, &"many words ".repeat(60)),
                page(4, "really", None, &"many words ".repeat(300)),
            ],
        }
    }

    const SONG: &str = "<div class=\"words\"><p>He said <em>&lt;b&gt;run&lt;/b&gt;</em> &amp; ran.</p>\
         <blockquote>Moon,<br>&quot;soon&quot;</blockquote></div>";

    #[test]
    fn on_paper_the_words_go_where_they_fit() {
        let html = HtmlRenderer.print(&booklet()).unwrap();
        assert_eq!(html.matches("<section").count(), 5);
        assert!(html.contains("<h1>Fox &amp; &lt;Owl&gt;</h1>"));
        for layout in ["title", "alone", "under", "beside", "long"] {
            let section = format!("<section class=\"{layout}\">");
            assert_eq!(html.matches(&section).count(), 1, "{layout}");
        }
        assert!(html.contains("Book page 12. Turn here at: “hello &lt;there&gt;”"));
        assert!(html.contains("src=\"data:image/svg+xml;base64,PHN2Zy8+\""));
        assert!(html.contains(SONG));
        assert!(html.contains("<footer><div>Book page 13.</div><span>2</span></footer>"));
        // The words say when to turn.
        assert!(!html.contains("“bye”"));
    }

    #[test]
    fn on_screen_there_is_a_page_for_each_picture_and_no_way_to_the_network() {
        let html = HtmlRenderer.screen(&booklet()).unwrap();
        assert_eq!(html.matches("<section").count(), 5);
        assert_eq!(html.matches("<section class=\"told\">").count(), 3);
        assert!(html.contains("Turn here at: “hello &lt;there&gt;”"));
        assert!(html.contains(SONG));
        assert!(html.contains("content=\"default-src 'none'; img-src data:;"));
        for id in ["back", "next", "smaller", "larger", "place"] {
            assert_eq!(html.matches(&format!("id=\"{id}\"")).count(), 1, "{id}");
        }
        assert!(!html.contains("http://") && !html.contains("https://"));
    }

    fn site_text() -> SiteText {
        SiteText {
            title: "Pictures & <more>".into(),
            lead: "A *lead*.".into(),
            sections: vec![ports::driven::SiteSection {
                heading: "What broke".into(),
                text: "*The house* came down.".into(),
            }],
            credit: "Drawn by someone.".into(),
            code: "https://example.com/code".into(),
            author_site: "https://example.com".into(),
        }
    }

    #[test]
    fn the_site_has_no_script_and_only_the_paths_it_was_given() {
        let link = BookLink {
            title: "Fox".into(),
            about: domain::words("A fox."),
            href: "fox/index.html".into(),
            cover: "fox/01.jpg".into(),
        };
        let home = HtmlRenderer.home(&site_text(), &[link]).unwrap();
        assert!(home.contains("<h1>Pictures &amp; &lt;more&gt;</h1>"));
        assert!(home.contains("<a href=\"fox/index.html\"><img src=\"fox/01.jpg\" alt=\"\">"));
        assert!(home.contains("<h2>What broke</h2>"));
        assert!(home.contains("<p><em>The house</em> came down.</p>"));
        assert!(home.contains("<footer><p>Drawn by someone.</p>"));
        assert!(home.contains("<meta name=\"description\" content=\"A lead.\">"));

        let book = ShownBook {
            title: "Fox".into(),
            about: domain::words("A fox."),
            home: "../index.html".into(),
            pages: vec![ShownPage {
                number: 3,
                words: domain::words("Hop <b>!"),
                picture: "03.jpg".into(),
            }],
        };
        let page = HtmlRenderer.book(&site_text(), &book).unwrap();
        assert!(page.contains("<a href=\"../index.html\">Pictures &amp; &lt;more&gt;</a>"));
        assert!(page.contains("<img src=\"03.jpg\" alt=\"Picture 3\" loading=\"lazy\">"));
        assert!(page.contains("<p>Hop &lt;b&gt;!</p>"));
        for html in [home, page] {
            assert!(!html.contains("<script"));
        }
    }

    /// Four short lines, six long ones, and a great many words.
    fn for_a_toddler(audience: Audience) -> Booklet {
        let mut booklet = booklet();
        booklet.audience = audience;
        let texts = [
            "Up, <Tom>!\nHop, *hop,\nhop*.\nUp!".to_owned(),
            "Up the hill goes Tom.\n".repeat(6),
            "many words ".repeat(300),
        ];
        booklet.pages.truncate(3);
        for (page, text) in booklet.pages.iter_mut().zip(texts) {
            page.words = domain::words_by_line(&text);
        }
        booklet
    }

    #[test]
    fn a_toddlers_few_words_are_large_and_keep_their_lines() {
        let lines = "<div class=\"words\"><p>Up, &lt;Tom&gt;!<br>Hop, <em>hop,<br>hop</em>.<br>\
                     Up!</p></div>";
        let large = for_a_toddler(Audience::Toddler);
        let print = HtmlRenderer.print(&large).unwrap();
        assert!(print.contains(lines), "{print}");
        for layout in ["under", "beside", "long"] {
            let section = format!("<section class=\"{layout}\">");
            assert_eq!(print.matches(&section).count(), 1, "{layout}");
        }
        let screen = HtmlRenderer.screen(&large).unwrap();
        assert!(screen.contains(lines), "{screen}");

        // Nothing of it is in any other book.
        let usual = for_a_toddler(Audience::Child);
        for (css, large, usual) in [
            (
                include_str!("print_large.css"),
                print,
                HtmlRenderer.print(&usual).unwrap(),
            ),
            (
                include_str!("screen_large.css"),
                screen,
                HtmlRenderer.screen(&usual).unwrap(),
            ),
        ] {
            assert!(large.contains(css) && !usual.contains(css));
        }
    }
}
