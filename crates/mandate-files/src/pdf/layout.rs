//! From pieces of text on a page to lines, as a person reads them.

use super::file::unsupported;
use super::seen::too_much;
use crate::FileFault;

/// What one step shows: a text with its place, its direction and its size.
#[derive(Clone, Debug)]
pub(crate) struct Piece {
    text: String,
    pub start: (f64, f64),
    end: (f64, f64),
    /// Where its last letter starts.
    last: (f64, f64),
    /// The direction of the writing, in whole degrees from 0 to 359.
    angle: i32,
    pub size: f64,
}

/// A gap this wide, in parts of the size, is a space.
const SPACE: f64 = 0.18;
/// A gap this wide is the space between two columns.
const COLUMN: f64 = 1.5;
/// Text this close to a line belongs to it.
const LINE: f64 = 0.35;
/// So many pairs of numbers on neighbouring lines are compared.
const MOST_PAIRS: usize = 50_000_000;

impl Piece {
    pub(crate) fn new(
        letters: &str,
        start: (f64, f64),
        along: (f64, f64),
        up: (f64, f64),
        width: f64,
    ) -> Piece {
        let degrees = along.1.atan2(along.0).to_degrees().round();
        let angle = (0..360)
            .find(|angle| {
                let angle = f64::from(*angle);
                (angle - degrees).abs() < 0.5 || (angle - 360.0 - degrees).abs() < 0.5
            })
            .unwrap_or(0);
        Piece {
            text: letters.to_owned(),
            start,
            end: (start.0 + along.0 * width, start.1 + along.1 * width),
            last: start,
            angle,
            size: up.0.hypot(up.1),
        }
    }

    /// The place as if the text ran from left to right.
    fn turned(&self, (x, y): (f64, f64)) -> (f64, f64) {
        let (sin, cos) = f64::from(self.angle).to_radians().sin_cos();
        (x * cos + y * sin, y * cos - x * sin)
    }

    /// Whether the letters stand after those of this piece.
    pub(crate) fn goes_on(&self, next: &Piece) -> bool {
        self.turned(next.start).0 >= self.turned(self.last).0 - 0.1 * self.size
    }

    /// Adds the next letters of the same step.
    pub(crate) fn add(&mut self, next: Piece) {
        let gap = self.turned(next.start).0 - self.turned(self.end).0;
        join(&mut self.text, &next.text, gap, self.size);
        self.end = next.end;
        self.last = next.last;
        self.size = self.size.max(next.size);
    }
}

fn join(out: &mut String, next: &str, gap: f64, size: f64) {
    if gap > COLUMN * size {
        let kept = out.trim_end().len();
        out.truncate(kept);
        out.push('\t');
        out.push_str(next.trim_start());
        return;
    }
    let is_open = !out.ends_with(char::is_whitespace) && !next.starts_with(char::is_whitespace);
    if is_open && !(-size / 2.0..=SPACE * size).contains(&gap) {
        out.push(' ');
    }
    out.push_str(next);
}

/// A piece on its line.
struct Part {
    from: f64,
    to: f64,
    y: f64,
    size: f64,
    text: String,
}

struct Line {
    y: f64,
    size: f64,
    parts: Vec<Part>,
}

/// The lines of a page, from top to bottom: first the upright text and then
/// text in other directions, by angle.
pub(crate) fn lines(pieces: &[Piece], turn: i32) -> Result<String, FileFault> {
    let upright = turn.rem_euclid(360);
    let mut angles: Vec<i32> = pieces.iter().map(|piece| piece.angle).collect();
    angles.sort_unstable_by_key(|angle| (*angle != upright, *angle));
    angles.dedup();
    let mut out: Vec<String> = Vec::new();
    let mut left = MOST_PAIRS;
    for angle in angles {
        let mut placed: Vec<Part> = pieces
            .iter()
            .filter(|piece| piece.angle == angle && !piece.text.trim().is_empty())
            .map(|piece| {
                let (from, y) = piece.turned(piece.start);
                Part {
                    from,
                    to: piece.turned(piece.end).0,
                    y,
                    size: piece.size,
                    text: piece.text.replace(char::is_whitespace, " "),
                }
            })
            .collect();
        placed.sort_by(|a, b| b.y.total_cmp(&a.y).then(a.from.total_cmp(&b.from)));
        let mut lines: Vec<Line> = Vec::new();
        for part in placed {
            match lines.last_mut() {
                Some(line) if (line.y - part.y).abs() <= LINE * line.size.min(part.size) => {
                    line.parts.push(part);
                }
                _ => lines.push(Line {
                    y: part.y,
                    size: part.size,
                    parts: vec![part],
                }),
            }
        }
        apart(&lines, &mut left)?;
        for line in lines {
            out.push(written(line)?);
        }
    }
    Ok(out.join("\n"))
}

fn raised() -> FileFault {
    unsupported("a small number above or below the line of another")
}

/// Refuses a small number that stands right beside another, higher or lower,
/// as in a price with raised cents or a number with a note.
fn apart(lines: &[Line], left: &mut usize) -> Result<(), FileFault> {
    let ends: Vec<Vec<&Part>> = lines
        .iter()
        .map(|line| {
            let parts = line.parts.iter();
            parts
                .filter(|part| ends_in_number(&part.text) || starts_with_number(&part.text))
                .collect()
        })
        .collect();
    let largest = |parts: &Vec<&Part>| parts.iter().map(|part| part.size).fold(0.0, f64::max);
    let sizes: Vec<f64> = ends.iter().map(largest).collect();
    let most = sizes.iter().copied().fold(0.0, f64::max);
    for (at, (upper, line)) in ends.iter().zip(lines).enumerate() {
        let below = ends.iter().zip(lines).skip(at.saturating_add(1));
        for (lower, _) in below.take_while(|(_, next)| line.y - next.y < 0.9 * most) {
            let pairs = upper.len().saturating_mul(lower.len()).saturating_add(1);
            *left = left.checked_sub(pairs).ok_or_else(too_much)?;
            for one in upper {
                for other in lower {
                    if is_raised(one, other) || is_raised(other, one) {
                        return Err(raised());
                    }
                }
            }
        }
    }
    Ok(())
}

fn starts_with_number(text: &str) -> bool {
    let text = text.trim_start();
    let text = text.strip_prefix(['.', ',']).unwrap_or(text);
    text.starts_with(|letter: char| letter.is_ascii_digit())
}

fn ends_in_number(text: &str) -> bool {
    let text = text.trim_end();
    let text = text.strip_suffix(['.', ',']).unwrap_or(text);
    text.ends_with(|letter: char| letter.is_ascii_digit())
}

/// Whether `next` goes on with the number of `part` in another size and at
/// another height.
fn is_raised(part: &Part, next: &Part) -> bool {
    let size = part.size.max(next.size);
    let height = (part.y - next.y).abs();
    part.size.min(next.size) < 0.85 * size
        && (0.08 * size..0.9 * size).contains(&height)
        && (-0.3 * size..0.25 * size).contains(&(next.from - part.to))
        && ends_in_number(&part.text)
        && starts_with_number(&next.text)
}

fn written(mut line: Line) -> Result<String, FileFault> {
    line.parts.sort_by(|a, b| a.from.total_cmp(&b.from));
    let mut out = String::new();
    let mut last: Option<Part> = None;
    for part in line.parts {
        if let Some(before) = &last {
            let size = before.size.min(part.size);
            let width = part.to - part.from;
            if before.text == part.text
                && (part.from - before.from).abs() < (0.15 * size).min(0.4 * width)
                && size > 0.8 * before.size.max(part.size)
            {
                continue;
            }
            if is_raised(before, &part) {
                return Err(raised());
            }
            let shared = before.to.min(part.to) - part.from;
            let has_digit = |text: &str| text.contains(|letter: char| letter.is_ascii_digit());
            if shared > 0.5 * size && has_digit(&before.text) && has_digit(&part.text) {
                return Err(FileFault::new("pdf_letters", "a number over another"));
            }
            join(&mut out, &part.text, part.from - before.to, size);
        } else {
            out.push_str(part.text.trim_start());
        }
        last = Some(part);
    }
    let kept = out.trim_end().len();
    out.truncate(kept);
    Ok(out)
}
