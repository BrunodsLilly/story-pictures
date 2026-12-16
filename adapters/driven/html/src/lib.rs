//! The booklet as one web page: US Letter, landscape, one picture per sheet,
//! with the cue in small print for the reader.

use base64::{Engine, engine::general_purpose::STANDARD};
use ports::driven::{Booklet, BookletPage, BookletRenderer, PortResult};

pub struct HtmlRenderer;

impl BookletRenderer for HtmlRenderer {
    fn render(&self, booklet: &Booklet) -> PortResult<String> {
        let title = escape(&booklet.title);
        let session = booklet.session;
        let mut out = format!(
            "<!DOCTYPE html>\n<html lang=\"en\"><head><meta charset=\"utf-8\">\
             <title>{title}, part {session}</title>\n<style>\n{}</style></head><body>\n\
             <section><h1>{title}</h1><p>Part {session}</p></section>\n",
            include_str!("booklet.css")
        );
        for page in &booklet.pages {
            out.push_str(&sheet(page));
        }
        out.push_str("</body></html>\n");
        Ok(out)
    }
}

fn sheet(page: &BookletPage) -> String {
    let place = page
        .page
        .map(|p| format!("Book page {p}. "))
        .unwrap_or_default();
    format!(
        "<section><img alt=\"Picture {n}\" src=\"data:{mime};base64,{data}\">\
         <footer><div>{place}Turn here at: “{cue}”</div><span>{n}</span></footer></section>\n",
        n = page.scene,
        mime = page.picture.format.mime(),
        data = STANDARD.encode(&page.picture.bytes),
        cue = escape(page.cue.trim()),
    )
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

    #[test]
    fn one_sheet_per_picture_with_its_cue() {
        let page = |scene, cue: &str, page| BookletPage {
            scene,
            cue: cue.into(),
            page,
            picture: Image::from_bytes(b"<svg/>".to_vec()).unwrap(),
        };
        let booklet = Booklet {
            title: "Fox & <Owl>".into(),
            session: 2,
            pages: vec![page(1, "hello <there>", Some(12)), page(2, "bye", None)],
        };
        let html = HtmlRenderer.render(&booklet).unwrap();
        assert_eq!(html.matches("<section>").count(), 3);
        assert!(html.contains("<h1>Fox &amp; &lt;Owl&gt;</h1>"));
        assert!(html.contains("Book page 12. Turn here at: “hello &lt;there&gt;”"));
        assert!(html.contains("<div>Turn here at: “bye”</div>"));
        assert!(html.contains("src=\"data:image/svg+xml;base64,PHN2Zy8+\""));
    }
}
