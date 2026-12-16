//! The booklet as one web page that needs nothing else: `print` for US Letter
//! paper and `screen` for a phone or a computer.

mod print;
mod screen;

use base64::{Engine, engine::general_purpose::STANDARD};
use domain::{Block, Line};
use ports::driven::{Booklet, BookletPage, BookletRenderer, PortResult};

pub struct HtmlRenderer;

impl BookletRenderer for HtmlRenderer {
    fn print(&self, booklet: &Booklet) -> PortResult<String> {
        Ok(print::document(booklet))
    }

    fn screen(&self, booklet: &Booklet) -> PortResult<String> {
        Ok(screen::document(booklet))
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
        let text = escape(&run.text);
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
    use domain::Image;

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
}
