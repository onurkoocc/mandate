//! Drawings that a person may read as letters: they have the height of one
//! and stand in a row, or beside a text as its next letter would.

use super::seen::{Frame, Letter, Mark, Point, around, common, is_empty, too_much};
use crate::FileFault;

/// One closed line of a drawing, or one stroke of a pen.
#[derive(Clone, Copy)]
pub(crate) struct Stroke {
    pub frame: Frame,
    /// A plain bar with its sides along the page.
    pub is_bar: bool,
}

/// The heights, in units of the page, of what may be a letter.
const HEIGHTS: std::ops::RangeInclusive<f64> = 3.0..=60.0;

/// Parts of one drawing that overlap, as the strokes of a letter do.
#[derive(Clone, Copy)]
struct Sign {
    frame: Frame,
    is_bar: bool,
}

impl Sign {
    fn width(&self) -> f64 {
        self.frame[2] - self.frame[0]
    }

    fn height(&self) -> f64 {
        self.frame[3] - self.frame[1]
    }

    /// Takes the other in when it stands at the same place of the line.
    fn joins(&mut self, other: &Sign) -> bool {
        let shared = self.frame[2].min(other.frame[2]) - self.frame[0].max(other.frame[0]);
        if shared < 0.3 * self.width().min(other.width()) {
            return false;
        }
        self.is_bar &= other.is_bar && self.frame == other.frame;
        let [left, bottom, right, top] = other.frame;
        let own = self.frame;
        self.frame = [
            own[0].min(left),
            own[1].min(bottom),
            own[2].max(right),
            own[3].max(top),
        ];
        true
    }
}

/// A letter on a line that runs from left to right.
struct Stand {
    from: f64,
    to: f64,
    y: f64,
    size: f64,
    is_digit: bool,
}

/// The place after the page is turned so that text of that direction, in
/// quarters of a circle, runs from left to right.
fn turned(quarter: u8, (x, y): Point) -> Point {
    match quarter {
        0 => (x, y),
        1 => (y, -x),
        2 => (-x, -y),
        _ => (-y, x),
    }
}

/// The quarter that a letter runs in, unless it runs askew.
fn quarter(letter: &Letter) -> Option<u8> {
    let (x, y) = letter.along;
    if y.abs() <= 0.05 * x.abs() {
        Some(if x > 0.0 { 0 } else { 2 })
    } else if x.abs() <= 0.05 * y.abs() {
        Some(if y > 0.0 { 1 } else { 3 })
    } else {
        None
    }
}

/// The signs of one drawing, line by line.
fn signs(quarter: u8, clip: Frame, strokes: &[Stroke]) -> Vec<Sign> {
    let mut all: Vec<Sign> = strokes
        .iter()
        .filter_map(|stroke| {
            let [left, bottom, right, top] = common(stroke.frame, clip);
            if is_empty([left, bottom, right, top]) {
                return None;
            }
            let ends = [(left, bottom), (right, top)].map(|end| turned(quarter, end));
            Some(Sign {
                frame: around(ends.into_iter()),
                is_bar: stroke.is_bar,
            })
        })
        .collect();
    all.sort_by(|a, b| a.frame[1].total_cmp(&b.frame[1]));
    let mut out = Vec::new();
    let mut line: Vec<Sign> = Vec::new();
    let mut top = f64::NEG_INFINITY;
    for sign in all {
        if sign.frame[1] > top {
            across(&mut line, &mut out);
        }
        top = top.max(sign.frame[3]);
        line.push(sign);
    }
    across(&mut line, &mut out);
    out
}

/// Joins the parts of a line that overlap, from left to right.
fn across(line: &mut Vec<Sign>, out: &mut Vec<Sign>) {
    line.sort_by(|a, b| a.frame[0].total_cmp(&b.frame[0]));
    let mut last: Option<Sign> = None;
    for sign in line.drain(..) {
        if !last.as_mut().is_some_and(|open| open.joins(&sign)) {
            out.extend(last.replace(sign));
        }
    }
    out.extend(last);
}

struct Line {
    letters: Vec<Stand>,
    largest: f64,
}

impl Line {
    /// The letters whose line a sign with that lower edge may stand on.
    fn near(&self, bottom: f64, left: &mut usize) -> Result<&[Stand], FileFault> {
        let from = bottom - 0.6 * self.largest;
        let to = bottom + 0.6 * self.largest;
        let first = self.letters.partition_point(|letter| letter.y < from);
        let last = self.letters.partition_point(|letter| letter.y <= to);
        let near = self.letters.get(first..last).unwrap_or_default();
        *left = left.checked_sub(near.len()).ok_or_else(too_much)?;
        Ok(near)
    }
}

/// Whether one sign stands as the next letter, as a sign of a number or as
/// the point in it.
fn is_part(sign: &Sign, near: &[Stand]) -> bool {
    let [left, bottom, right, top] = sign.frame;
    let (mut is_after, mut is_before) = (false, false);
    for letter in near {
        let part = |length: f64| length / letter.size;
        let (low, high) = (part(bottom - letter.y), part(top - letter.y));
        let (wide, tall) = (part(sign.width()), part(sign.height()));
        let (after, before) = (part(left - letter.to), part(letter.from - right));
        let is_close = (-0.12..0.2).contains(&after) || (-0.12..0.2).contains(&before);
        let is_letter = if sign.is_bar {
            low > -0.1 && high < 0.95 && tall > 0.4 && wide < 0.35
        } else {
            low > -0.35 && high < 1.1 && tall > 0.35 && wide < 1.3
        };
        let is_dash = letter.is_digit
            && tall < 0.2
            && (0.25..0.9).contains(&wide)
            && (0.15..0.5).contains(&f64::midpoint(low, high));
        let is_near = (-0.1..0.35).contains(&after) || (-0.1..0.35).contains(&before);
        if (is_letter && is_close) || (is_dash && is_near) {
            return true;
        }
        let is_point = letter.is_digit
            && (0.04..0.25).contains(&wide)
            && (0.04..0.45).contains(&tall)
            && low > -0.25
            && high < 0.3;
        is_after |= is_point && (-0.15..0.25).contains(&after);
        is_before |= is_point && (-0.15..0.25).contains(&before);
    }
    is_after && is_before
}

/// Signs of about one height that follow each other on one line.
struct Row {
    frame: Frame,
    count: usize,
    has_shape: bool,
}

fn rows(mut signs: Vec<Sign>) -> Vec<Row> {
    signs.retain(|sign| {
        let (width, height) = (sign.width(), sign.height());
        HEIGHTS.contains(&height) && width <= 1.5 * height && width >= 0.05 * height
    });
    signs.sort_by(|a, b| a.frame[1].total_cmp(&b.frame[1]));
    let mut out = Vec::new();
    let mut line: Vec<Sign> = Vec::new();
    for sign in signs {
        if line
            .first()
            .is_some_and(|first| sign.frame[1] - first.frame[1] > 0.3 * first.height())
        {
            follow(&mut line, &mut out);
        }
        line.push(sign);
    }
    follow(&mut line, &mut out);
    out
}

fn follow(line: &mut Vec<Sign>, out: &mut Vec<Row>) {
    line.sort_by(|a, b| a.frame[0].total_cmp(&b.frame[0]));
    let mut last: Option<(Row, Sign)> = None;
    for sign in line.drain(..) {
        if let Some((row, before)) = &mut last {
            if before.joins(&sign) {
                row.has_shape |= !sign.is_bar;
                row.frame = around(corners(row.frame).chain(corners(sign.frame)));
                continue;
            }
            let ratio = sign.height() / before.height();
            if sign.frame[0] - before.frame[2] <= 0.7 * before.height()
                && (0.5..2.0).contains(&ratio)
            {
                row.count = row.count.saturating_add(1);
                row.has_shape |= !sign.is_bar;
                row.frame = around(corners(row.frame).chain(corners(sign.frame)));
                *before = sign;
                continue;
            }
        }
        let next = Row {
            frame: sign.frame,
            count: 1,
            has_shape: !sign.is_bar,
        };
        out.extend(last.replace((next, sign)).map(|(row, _)| row));
    }
    out.extend(last.map(|(row, _)| row));
}

fn corners([left, bottom, right, top]: Frame) -> impl Iterator<Item = Point> {
    [(left, bottom), (right, top)].into_iter()
}

/// Whether the row goes on from a text or leads to one.
fn is_beside(row: &Row, near: &[Stand]) -> bool {
    let [left, bottom, right, top] = row.frame;
    let most = if row.count > 2 { 2.5 } else { 1.0 };
    near.iter().any(|letter| {
        let part = |length: f64| length / letter.size;
        (-0.35..0.35).contains(&part(bottom - letter.y))
            && (0.4..1.3).contains(&part(top - bottom))
            && ((-0.2..most).contains(&part(left - letter.to))
                || (-0.2..most).contains(&part(letter.from - right)))
    })
}

/// Refuses a page with a drawing that goes on with a text. Otherwise says
/// whether a row of drawings may be letters. `upright` is the direction of
/// the text of an upright page, in quarters of a circle.
pub(crate) fn find(
    drawings: &[(Frame, Vec<Stroke>)],
    letters: &[&Letter],
    upright: u8,
    left: &mut usize,
) -> Result<bool, FileFault> {
    let mut is_found = false;
    for quarter_now in 0..4 {
        let mut stands: Vec<Stand> = letters
            .iter()
            .filter(|letter| quarter(letter) == Some(quarter_now))
            .map(|letter| {
                let (from, y) = turned(quarter_now, letter.at);
                Stand {
                    from,
                    to: from + letter.along.0.hypot(letter.along.1),
                    y,
                    size: letter.up.0.hypot(letter.up.1),
                    is_digit: letter.mark == Mark::Digit,
                }
            })
            .filter(|letter| letter.size > 0.0)
            .collect();
        if stands.is_empty() && quarter_now != upright {
            continue;
        }
        stands.sort_by(|a, b| a.y.total_cmp(&b.y));
        let line = Line {
            largest: stands.iter().map(|letter| letter.size).fold(0.0, f64::max),
            letters: stands,
        };
        let mut all = Vec::new();
        for (clip, strokes) in drawings {
            *left = left.checked_sub(strokes.len()).ok_or_else(too_much)?;
            all.extend(signs(quarter_now, *clip, strokes));
        }
        for sign in &all {
            if sign.height() <= 1.3 * line.largest
                && sign.width() <= 1.3 * line.largest
                && is_part(sign, line.near(sign.frame[1], left)?)
            {
                return Err(drawn());
            }
        }
        for row in rows(all) {
            if row.count < 2 || !row.has_shape {
                continue;
            }
            if is_beside(&row, line.near(row.frame[1], left)?) {
                return Err(drawn());
            }
            is_found |= row.count > 2;
        }
    }
    Ok(is_found)
}

pub(crate) fn drawn() -> FileFault {
    FileFault::new("pdf_letters", "a letter is a drawing")
}
