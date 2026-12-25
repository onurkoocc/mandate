use mandate_lang::{comments, compile_text, print};

use crate::text::seen;
use crate::words::{ENGLISH, fill};

/// A program text as a person reads it before trusting a signature: printed
/// from the IR, with each comment of the file marked as not signed (LOCK-75).
/// It reads back as the same program. `None` when the text is no program.
#[must_use]
pub fn printed(source: &str) -> Option<String> {
    let (reading, _) = compile_text(source.as_bytes()).ok()?;
    let mut out = print(&reading.program);
    let comments = comments(source).ok()?;
    if !comments.is_empty() {
        out.push('\n');
    }
    for comment in comments {
        let marked = fill(ENGLISH.not_signed, &[&seen(comment)]);
        out.push_str(&format!("// {marked}\n"));
    }
    Some(out)
}
