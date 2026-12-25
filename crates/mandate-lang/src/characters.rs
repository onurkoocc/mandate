use crate::Refusal;
use crate::ir::At;

fn is_hidden(c: char) -> bool {
    matches!(c,
        '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{115f}' | '\u{1160}' | '\u{17b4}' | '\u{17b5}'
        | '\u{180b}'..='\u{180f}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}'
        | '\u{2060}'..='\u{206f}' | '\u{3164}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}'
        | '\u{ffa0}' | '\u{fff0}'..='\u{fffb}' | '\u{1bca0}'..='\u{1bca3}'
        | '\u{1d173}'..='\u{1d17a}' | '\u{e0000}'..='\u{e0fff}')
}

/// The first character that a program must not hold (IR-5), with its offset.
pub(crate) fn refused(text: &str) -> Option<(usize, char)> {
    text.char_indices()
        .find(|(_, c)| *c != '\t' && *c != '\n' && is_unseen(*c))
}

/// Whether a reader does not see `c`, or it changes the direction or the lines
/// of writing (IR-5). Tab and line feed are among them; a program may hold
/// those two.
#[must_use]
pub fn is_unseen(c: char) -> bool {
    c.is_control() || is_hidden(c)
}

pub(crate) fn text_control(c: char, at: At) -> Refusal {
    let code = format!("U+{:04X}", u32::from(c));
    Refusal::new(
        "text_control",
        at,
        format!("Remove the character {code}, which a reader does not see."),
    )
    .naming(code)
}
