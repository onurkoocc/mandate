use std::io::{self, BufRead};

pub(crate) const MOST: usize = 4 * 1024 * 1024;

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Line {
    Bytes(Vec<u8>),
    TooLong(usize),
}

pub(crate) fn next(input: &mut dyn BufRead, most: usize) -> io::Result<Option<Line>> {
    let mut kept = Vec::new();
    let mut size = 0_usize;
    loop {
        let part = match input.fill_buf() {
            Ok(part) => part,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        };
        let end = part.iter().position(|b| *b == b'\n');
        let text = part.get(..end.unwrap_or(part.len())).unwrap_or_default();
        let is_over = part.is_empty();
        let used = text.len().saturating_add(usize::from(end.is_some()));
        size = size.saturating_add(text.len());
        if size > most {
            kept = Vec::new();
        } else {
            kept.extend_from_slice(text);
        }
        input.consume(used);
        if end.is_none() && !is_over {
            continue;
        }
        if end.is_none() && size == 0 {
            return Ok(None);
        }
        return Ok(Some(if size > most {
            Line::TooLong(size)
        } else {
            Line::Bytes(kept)
        }));
    }
}
