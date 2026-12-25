//! From pieces of text on a page to lines, as a person reads them.

/// What one step shows: a text with its place, its direction and its size.
#[derive(Clone, Debug)]
pub(crate) struct Piece {
    text: String,
    pub start: (f64, f64),
    end: (f64, f64),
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
            angle,
            size: up.0.hypot(up.1),
        }
    }

    /// The place as if the text ran from left to right.
    fn turned(&self, (x, y): (f64, f64)) -> (f64, f64) {
        let (sin, cos) = f64::from(self.angle).to_radians().sin_cos();
        (x * cos + y * sin, y * cos - x * sin)
    }

    /// Adds the next letters of the same step.
    pub(crate) fn add(&mut self, next: Piece) {
        let gap = self.turned(next.start).0 - self.turned(self.end).0;
        join(&mut self.text, &next.text, gap, self.size);
        self.end = next.end;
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

struct Line {
    y: f64,
    size: f64,
    pieces: Vec<(f64, f64, String)>,
}

/// The lines of a page, from top to bottom: first the upright text and then
/// text in other directions, by angle.
pub(crate) fn lines(pieces: &[Piece], turn: i32) -> String {
    let upright = turn.rem_euclid(360);
    let mut angles: Vec<i32> = pieces.iter().map(|piece| piece.angle).collect();
    angles.sort_unstable_by_key(|angle| (*angle != upright, *angle));
    angles.dedup();
    let mut out: Vec<String> = Vec::new();
    for angle in angles {
        let mut placed: Vec<(f64, f64, &Piece)> = pieces
            .iter()
            .filter(|piece| piece.angle == angle && !piece.text.trim().is_empty())
            .map(|piece| {
                let (x, y) = piece.turned(piece.start);
                (x, y, piece)
            })
            .collect();
        placed.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.total_cmp(&b.0)));
        let mut lines: Vec<Line> = Vec::new();
        for (x, y, piece) in placed {
            let end = piece.turned(piece.end).0;
            let text = piece.text.replace(char::is_whitespace, " ");
            match lines.last_mut() {
                Some(line) if (line.y - y).abs() <= LINE * line.size.min(piece.size) => {
                    line.pieces.push((x, end, text));
                }
                _ => lines.push(Line {
                    y,
                    size: piece.size,
                    pieces: vec![(x, end, text)],
                }),
            }
        }
        out.extend(lines.into_iter().map(written));
    }
    out.join("\n")
}

fn written(mut line: Line) -> String {
    line.pieces.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out = String::new();
    let mut last: Option<(f64, f64, String)> = None;
    for (x, end, text) in line.pieces {
        if let Some((before, until, same)) = &last {
            if *same == text && (x - before).abs() < 0.15 * line.size {
                continue;
            }
            join(&mut out, &text, x - until, line.size);
        } else {
            out.push_str(text.trim_start());
        }
        last = Some((x, end, text));
    }
    let kept = out.trim_end().len();
    out.truncate(kept);
    out
}
