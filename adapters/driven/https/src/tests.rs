use serde_json::json;

use crate::{json::events, stand_in::streamed};

#[test]
fn a_streamed_answer_is_read_whatever_its_line_ends() {
    let wanted = vec![json!({"type": "a", "text": "ü\n\nx"}), json!({"type": "b"})];
    let stream = streamed(&wanted);
    assert_eq!(events(&stream), Some(wanted.clone()));
    assert_eq!(events(&stream.replace('\n', "\r\n")), Some(wanted.clone()));
    // Comments and the mark for the end are no events, and the last empty line
    // may be missing.
    let odd = format!(": hello\n\n{}", stream.trim_end());
    assert_eq!(events(&odd), Some(wanted.clone()));
    assert_eq!(events(&format!("{stream}data: [DONE]\n\n")), Some(wanted));
    assert_eq!(
        events("data: {\"a\":\ndata: 1}\n\n"),
        Some(vec![json!({"a": 1})])
    );
    assert_eq!(events(""), Some(vec![]));
    assert_eq!(events("data: {\"a\n\n"), None);
}
