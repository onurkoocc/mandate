//! What a person sees of the text of a page. Each letter is compared with
//! what was painted below it and over it, at five places inside the letter.

use std::rc::Rc;

use super::file::unsupported;
use super::paint::{Ink, Tint};
use super::signs::{self, Stroke};
use crate::FileFault;

pub(crate) type Point = (f64, f64);
/// Left, bottom, right, top.
pub(crate) type Frame = [f64; 4];

pub(crate) const EVERYWHERE: Frame = [
    f64::NEG_INFINITY,
    f64::NEG_INFINITY,
    f64::INFINITY,
    f64::INFINITY,
];
const BANDS: usize = 64;
const MOST_AREAS: usize = 300_000;
const MOST_POINTS: usize = 3_000_000;
const MOST_CLIPS: usize = 64;
/// Of a letter this much has to be left, in parts of its colour.
const FAINT: f64 = 1.0 / 16.0;
/// The places in a letter, in parts of its width and of the size.
const PLACES: [Point; 5] = [
    (0.5, 0.32),
    (0.25, 0.15),
    (0.75, 0.15),
    (0.25, 0.5),
    (0.75, 0.5),
];
/// The same in a point or a comma, and in a dash.
const IN_POINT: [Point; 5] = [
    (0.5, 0.05),
    (0.35, 0.03),
    (0.65, 0.03),
    (0.35, 0.09),
    (0.65, 0.09),
];
const IN_DASH: [Point; 5] = [
    (0.5, 0.27),
    (0.25, 0.25),
    (0.75, 0.25),
    (0.25, 0.3),
    (0.75, 0.3),
];
/// So many of the places decide.
const MOST_PLACES: usize = 3;

/// Whether a shape stands beside a letter as the next letter would: as high as
/// one, on the same line and close to it.
fn is_beside([left, bottom, right, top]: Frame, letter: &Letter) -> bool {
    let [(x, y), (ax, ay), (ux, uy)] = [letter.at, letter.along, letter.up];
    let (width, size) = (ax.hypot(ay), ux.hypot(uy));
    let corners = [(left, bottom), (right, bottom), (right, top), (left, top)];
    let turned = corners.map(|(cx, cy)| {
        let (dx, dy) = (cx - x, cy - y);
        (
            (dx * ax + dy * ay) / (width * size),
            (dx * ux + dy * uy) / (size * size),
        )
    });
    let [from, low, to, high] = around(turned.into_iter());
    low > -0.5
        && high < 1.3
        && high - low > 0.2
        && to - from < 1.3
        && ((-0.2..0.12).contains(&to) || (-0.12..0.2).contains(&(from - width / size)))
}

fn within(frame: Frame, (x, y): Point) -> bool {
    let [left, bottom, right, top] = frame;
    (left..=right).contains(&x) && (bottom..=top).contains(&y)
}

pub(crate) fn common(a: Frame, b: Frame) -> Frame {
    let ([a, b, c, d], [p, q, r, s]) = (a, b);
    [a.max(p), b.max(q), c.min(r), d.min(s)]
}

pub(crate) fn is_empty([left, bottom, right, top]: Frame) -> bool {
    !(left < right && bottom < top)
}

pub(crate) fn around(points: impl Iterator<Item = Point>) -> Frame {
    let nothing = [
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    ];
    points.fold(nothing, |[left, bottom, right, top], (x, y)| {
        [left.min(x), bottom.min(y), right.max(x), top.max(y)]
    })
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Rule {
    NonZero,
    EvenOdd,
    /// Inside of any of the rings.
    Any,
}

#[derive(Clone, Debug)]
pub(crate) enum Shape {
    Box(Frame),
    Rings(Vec<Vec<Point>>, Rule),
}

/// How often a ring goes around a point, with its direction.
fn turns(ring: &[Point], (x, y): Point) -> i32 {
    let mut turns = 0_i32;
    let ends = ring.iter().skip(1).chain(ring.first());
    for ((ax, ay), (bx, by)) in ring.iter().zip(ends) {
        let side = (bx - ax) * (y - ay) - (x - ax) * (by - ay);
        if *ay <= y && *by > y && side > 0.0 {
            turns = turns.saturating_add(1);
        } else if *ay > y && *by <= y && side < 0.0 {
            turns = turns.saturating_sub(1);
        }
    }
    turns
}

impl Shape {
    /// A shape, as a box where it is one.
    pub(crate) fn of(rings: Vec<Vec<Point>>, rule: Rule) -> Shape {
        if let [ring] = rings.as_slice()
            && let [a, b, c, d, rest @ ..] = ring.as_slice()
            && rest.iter().all(|point| point == a)
            && ((a.0 == b.0 && b.1 == c.1 && c.0 == d.0 && d.1 == a.1)
                || (a.1 == b.1 && b.0 == c.0 && c.1 == d.1 && d.0 == a.0))
        {
            return Shape::Box(around(ring.iter().copied()));
        }
        Shape::Rings(rings, rule)
    }

    fn frame(&self) -> Frame {
        match self {
            Shape::Box(frame) => *frame,
            Shape::Rings(rings, _) => around(rings.iter().flatten().copied()),
        }
    }

    fn points(&self) -> usize {
        match self {
            Shape::Box(_) => 1,
            Shape::Rings(rings, _) => rings
                .iter()
                .fold(1, |all: usize, ring| all.saturating_add(ring.len())),
        }
    }

    fn holds(&self, point: Point) -> bool {
        match self {
            Shape::Box(frame) => within(*frame, point),
            Shape::Rings(rings, rule) => {
                let mut turns = rings.iter().map(|ring| turns(ring, point));
                match rule {
                    Rule::NonZero => turns.fold(0, i32::saturating_add) != 0,
                    Rule::EvenOdd => turns.fold(0, i32::saturating_add) & 1 != 0,
                    Rule::Any => turns.any(|turns| turns != 0),
                }
            }
        }
    }
}

/// The lines that the next step paints or clips by.
#[derive(Debug, Default)]
pub(crate) struct Path {
    rings: Vec<Vec<Point>>,
    at: Point,
    points: usize,
}

impl Path {
    fn push(&mut self, point: Point) -> Result<(), FileFault> {
        self.points = self.points.saturating_add(1);
        if self.points > MOST_POINTS {
            return Err(too_much());
        }
        self.at = point;
        match self.rings.last_mut() {
            Some(ring) => ring.push(point),
            None => self.rings.push(vec![point]),
        }
        Ok(())
    }

    pub(crate) fn start(&mut self, point: Point) -> Result<(), FileFault> {
        self.rings.push(Vec::new());
        self.push(point)
    }

    pub(crate) fn line(&mut self, point: Point) -> Result<(), FileFault> {
        self.push(point)
    }

    /// The point where the last step ended.
    pub(crate) fn end(&self) -> Point {
        self.at
    }

    pub(crate) fn curve(&mut self, a: Point, b: Point, end: Point) -> Result<(), FileFault> {
        let start = self.at;
        for step in 1..=8 {
            let t = f64::from(step) / 8.0;
            let u = 1.0 - t;
            let part = |p: f64, q: f64, r: f64, s: f64| {
                u * u * u * p + 3.0 * u * u * t * q + 3.0 * u * t * t * r + t * t * t * s
            };
            self.push((
                part(start.0, a.0, b.0, end.0),
                part(start.1, a.1, b.1, end.1),
            ))?;
        }
        Ok(())
    }

    pub(crate) fn close(&mut self) -> Result<(), FileFault> {
        let first = self.rings.last().and_then(|ring| ring.first()).copied();
        if let Some(first) = first {
            self.push(first)?;
            self.start(first)?;
        }
        Ok(())
    }

    pub(crate) fn filled(&self, rule: Rule) -> Shape {
        let rings = self.rings.iter().filter(|ring| ring.len() > 2);
        Shape::of(rings.cloned().collect(), rule)
    }

    /// What a pen of that width covers; `is_long` when it goes on past the
    /// ends of a line.
    pub(crate) fn stroked(&self, width: f64, is_long: bool) -> Shape {
        let half = width.max(0.25) / 2.0;
        let mut rings = Vec::new();
        for ring in &self.rings {
            for ((ax, ay), (bx, by)) in ring.iter().zip(ring.iter().skip(1)) {
                let length = (bx - ax).hypot(by - ay);
                let (x, y) = if length > 0.0 {
                    ((bx - ax) / length * half, (by - ay) / length * half)
                } else if is_long {
                    (half, 0.0)
                } else {
                    continue;
                };
                let (p, q) = if is_long { (x, y) } else { (0.0, 0.0) };
                rings.push(vec![
                    (ax - p - y, ay - q + x),
                    (ax - p + y, ay - q - x),
                    (bx + p + y, by + q - x),
                    (bx + p - y, by + q + x),
                ]);
            }
        }
        Shape::Rings(rings, Rule::Any)
    }
}

/// Where drawing has an effect.
#[derive(Clone, Debug)]
pub(crate) struct Clip {
    frame: Frame,
    shapes: Vec<Rc<Shape>>,
}

impl Clip {
    pub(crate) const NONE: Clip = Clip {
        frame: EVERYWHERE,
        shapes: Vec::new(),
    };

    pub(crate) fn within(&self, shape: Shape) -> Result<Clip, FileFault> {
        let mut out = Clip {
            frame: common(self.frame, shape.frame()),
            shapes: self.shapes.clone(),
        };
        if matches!(shape, Shape::Rings(..)) {
            if out.shapes.len() >= MOST_CLIPS {
                return Err(unsupported("drawings cut out of each other"));
            }
            out.shapes.push(Rc::new(shape));
        }
        Ok(out)
    }

    fn holds(&self, point: Point) -> bool {
        within(self.frame, point) && self.shapes.iter().all(|shape| shape.holds(point))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Blend {
    Normal,
    Multiply,
    Other,
}

/// How something is laid over what is below it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Paint {
    pub ink: Ink,
    /// From 0, nothing of it is seen, to 1.
    pub alpha: f64,
    pub blend: Blend,
    /// A mask may take away a part of it.
    pub is_masked: bool,
}

impl Paint {
    fn is_whole(&self) -> bool {
        self.ink.is_whole && !self.is_masked
    }

    fn over(&self, below: Tint) -> Tint {
        let top = match self.blend {
            Blend::Normal => self.ink.tint,
            Blend::Multiply => self.ink.tint.times(below),
            Blend::Other => Tint::ANY,
        };
        let out = top.over(below, self.alpha);
        if self.is_whole() { out } else { out.or(below) }
    }

    /// How much of what is below it is left to see.
    fn left(&self) -> f64 {
        if self.is_whole() && self.blend == Blend::Normal {
            1.0 - self.alpha
        } else {
            1.0
        }
    }
}

struct Area {
    frame: Frame,
    shape: Shape,
    clip: Rc<Clip>,
    /// None for a picture, whose colours are not read.
    paint: Option<Paint>,
    /// The letter that this is the drawing of.
    owner: Option<usize>,
}

impl Area {
    /// The parts of a drawing that may be letters.
    fn strokes(&self) -> Vec<Stroke> {
        match &self.shape {
            Shape::Box(frame) => vec![Stroke {
                frame: *frame,
                is_bar: true,
            }],
            Shape::Rings(rings, rule) => {
                let bar = |ring: &Vec<Point>| {
                    *rule == Rule::Any
                        && matches!(Shape::of(vec![ring.clone()], Rule::NonZero), Shape::Box(_))
                };
                let strokes = rings.iter().map(|ring| Stroke {
                    frame: around(ring.iter().copied()),
                    is_bar: bar(ring),
                });
                strokes.collect()
            }
        }
    }
}

/// Which part of its line a letter fills.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mark {
    Digit,
    Point,
    Dash,
    Other,
}

impl Mark {
    pub(crate) fn of(letters: &str) -> Mark {
        let mut all = letters.trim().chars();
        match (all.next(), all.next()) {
            (Some('0'..='9'), None) => Mark::Digit,
            (Some('.' | ','), None) => Mark::Point,
            (Some('-' | '\u{2010}'..='\u{2015}' | '\u{2212}'), None) => Mark::Dash,
            _ => Mark::Other,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Letter {
    pub at: Point,
    /// Its direction, as long as it is wide.
    pub along: Point,
    /// Its upright, as long as the text is high.
    pub up: Point,
    pub mark: Mark,
    pub number: usize,
}

/// The letters of one step.
struct Shown {
    /// The number of areas that were painted before.
    order: usize,
    paints: Vec<Paint>,
    clip: Rc<Clip>,
    letters: Vec<Letter>,
}

/// Everything that is painted on a page.
#[derive(Default)]
pub(crate) struct Scene {
    /// The letter whose drawing is painted now.
    pub owner: Option<usize>,
    areas: Vec<Area>,
    shown: Vec<Shown>,
    points: usize,
}

/// How the text of a page and its pictures meet.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Pictures {
    /// A picture was laid over text.
    pub is_over: bool,
    /// Text stands on a picture.
    pub is_below: bool,
    /// A row of drawings may be letters.
    pub is_drawn: bool,
}

enum Sight {
    Hidden,
    Unsure,
    Seen(Pictures),
}

pub(crate) fn too_much() -> FileFault {
    FileFault::too_large("the PDF draws too much to be compared with its text")
}

impl Scene {
    pub(crate) fn add(
        &mut self,
        shape: Shape,
        clip: &Rc<Clip>,
        paint: Option<Paint>,
    ) -> Result<(), FileFault> {
        let frame = common(shape.frame(), clip.frame);
        if is_empty(frame) {
            return Ok(());
        }
        self.points = self.points.saturating_add(shape.points());
        if self.areas.len() >= MOST_AREAS || self.points > MOST_POINTS {
            return Err(too_much());
        }
        self.areas.push(Area {
            frame,
            shape,
            clip: Rc::clone(clip),
            paint,
            owner: self.owner,
        });
        Ok(())
    }

    /// How many areas were painted so far.
    pub(crate) fn count(&self) -> usize {
        self.areas.len()
    }

    /// Letters that stand over the first `order` areas.
    pub(crate) fn show(
        &mut self,
        order: usize,
        letters: Vec<Letter>,
        clip: &Rc<Clip>,
        paints: Vec<Paint>,
    ) {
        self.shown.push(Shown {
            order,
            paints,
            clip: Rc::clone(clip),
            letters,
        });
    }

    /// Refuses the page when a letter is not seen or is a drawing. `upright`
    /// is the direction of its text in quarters of a circle, `left` is how
    /// much may still be compared.
    pub(crate) fn judge(
        &self,
        [_, bottom, _, top]: Frame,
        upright: u8,
        left: &mut usize,
    ) -> Result<Pictures, FileFault> {
        let height = (top - bottom) / 64.0;
        let edges: Vec<f64> = (0..64_u8)
            .map(|band| bottom + height * f64::from(band))
            .collect();
        let band = |y: f64| edges.partition_point(|edge| *edge <= y).saturating_sub(1);
        let mut bands: Vec<Vec<usize>> = vec![Vec::new(); BANDS];
        for (at, area) in self.areas.iter().enumerate() {
            let [_, from, _, to] = area.frame;
            for band in bands.get_mut(band(from)..=band(to)).unwrap_or_default() {
                band.push(at);
            }
        }
        let mut found = Pictures::default();
        for shown in &self.shown {
            let points = shown.letters.iter().flat_map(places);
            let [left_end, from, right_end, to] = around(points);
            let size = shown.letters.iter();
            let size = size.map(|letter| letter.up.0.hypot(letter.up.1));
            let size = size.fold(0.0, f64::max);
            let (from, to) = (from - size, to + size);
            let frame = [left_end - size, from, right_end + size, to];
            let mut near: Vec<usize> = Vec::new();
            for band in bands.get(band(from)..=band(to)).unwrap_or_default() {
                *left = left.checked_sub(band.len()).ok_or_else(too_much)?;
                near.extend(band.iter().filter(|at| {
                    let area = self.areas.get(**at);
                    area.is_some_and(|area| {
                        let [left, bottom, right, top] = common(area.frame, frame);
                        left <= right && bottom <= top
                    })
                }));
            }
            near.sort_unstable();
            near.dedup();
            let (below, above) = near.split_at(near.partition_point(|at| *at < shown.order));
            for letter in &shown.letters {
                let pictures = self.letter(letter, shown, below, above, left)?;
                found.is_over |= pictures.is_over;
                found.is_below |= pictures.is_below;
            }
        }
        let is_seen = |paint: &Paint| paint.alpha > FAINT;
        let drawings: Vec<(Frame, Vec<Stroke>)> = self
            .areas
            .iter()
            .filter(|area| area.owner.is_none() && area.paint.as_ref().is_some_and(is_seen))
            .map(|area| (area.frame, area.strokes()))
            .collect();
        let letters = self.shown.iter().flat_map(|shown| &shown.letters);
        let letters: Vec<&Letter> = letters.collect();
        found.is_drawn = signs::find(&drawings, &letters, upright, left)?;
        Ok(found)
    }

    fn letter(
        &self,
        letter: &Letter,
        shown: &Shown,
        below: &[usize],
        above: &[usize],
        left: &mut usize,
    ) -> Result<Pictures, FileFault> {
        let (mut hidden, mut unsure, mut over, mut under) = (0_usize, 0_usize, 0_usize, 0_usize);
        for area in below
            .iter()
            .chain(above)
            .filter_map(|at| self.areas.get(*at))
        {
            let is_sign = area.paint.is_some()
                && area.owner.is_none()
                && matches!(area.shape, Shape::Rings(_, rule) if rule != Rule::Any);
            if is_sign && is_beside(area.frame, letter) {
                return Err(signs::drawn());
            }
        }
        for point in places(letter) {
            match self.sight(point, letter.number, shown, below, above, left)? {
                Sight::Hidden => hidden = hidden.saturating_add(1),
                Sight::Unsure => unsure = unsure.saturating_add(1),
                Sight::Seen(pictures) => {
                    over = over.saturating_add(usize::from(pictures.is_over));
                    under = under.saturating_add(usize::from(pictures.is_below));
                }
            }
        }
        if hidden >= MOST_PLACES {
            return Err(FileFault::new("pdf_hidden_text", ""));
        }
        if hidden.saturating_add(unsure) >= MOST_PLACES {
            return Err(unsupported(
                "a text that may have the colour of its background",
            ));
        }
        Ok(Pictures {
            is_over: over >= MOST_PLACES,
            is_below: under >= MOST_PLACES,
            is_drawn: false,
        })
    }

    /// The areas of `near` that hold the point, without the drawing of the
    /// letter itself.
    fn holding(
        &self,
        point: Point,
        own: usize,
        near: &[usize],
        left: &mut usize,
    ) -> Result<Vec<&Area>, FileFault> {
        let mut out = Vec::new();
        *left = left.checked_sub(near.len()).ok_or_else(too_much)?;
        for area in near.iter().filter_map(|at| self.areas.get(*at)) {
            if area.owner != Some(own) && within(area.frame, point) {
                let clips = area.clip.shapes.iter();
                let cost = clips.fold(area.shape.points(), |all, shape| {
                    all.saturating_add(shape.points())
                });
                *left = left.checked_sub(cost).ok_or_else(too_much)?;
                if area.shape.holds(point) && area.clip.holds(point) {
                    out.push(area);
                }
            }
        }
        Ok(out)
    }

    fn sight(
        &self,
        point: Point,
        own: usize,
        shown: &Shown,
        below: &[usize],
        above: &[usize],
        left: &mut usize,
    ) -> Result<Sight, FileFault> {
        for shape in &shown.clip.shapes {
            *left = left.checked_sub(shape.points()).ok_or_else(too_much)?;
        }
        if !shown.clip.holds(point) {
            return Ok(Sight::Hidden);
        }
        let (mut ground, mut pictures) = (Tint::WHITE, Pictures::default());
        for area in self.holding(point, own, below, left)? {
            match &area.paint {
                Some(paint) => {
                    ground = paint.over(ground);
                    pictures.is_below &= paint.left() > FAINT;
                }
                None => {
                    ground = Tint::ANY;
                    pictures.is_below = true;
                }
            }
        }
        let above = self.holding(point, own, above, left)?;
        let mut best = Sight::Hidden;
        for paint in &shown.paints {
            let (mut with, mut without) = (paint.over(ground), ground);
            let mut kept = paint.alpha;
            for area in &above {
                match &area.paint {
                    Some(paint) => {
                        with = paint.over(with);
                        without = paint.over(without);
                        kept *= paint.left();
                    }
                    None => pictures.is_over = true,
                }
            }
            if kept <= FAINT {
                continue;
            }
            if pictures.is_below || !with.may_equal(without) {
                return Ok(Sight::Seen(pictures));
            }
            if !(with.is_exact() && without.is_exact()) {
                best = Sight::Unsure;
            }
        }
        Ok(best)
    }
}

fn places(letter: &Letter) -> impl Iterator<Item = Point> {
    let [(x, y), (ax, ay), (ux, uy)] = [letter.at, letter.along, letter.up];
    let places = match letter.mark {
        Mark::Point => &IN_POINT,
        Mark::Dash => &IN_DASH,
        Mark::Digit | Mark::Other => &PLACES,
    };
    places
        .iter()
        .map(move |(along, up)| (x + ax * along + ux * up, y + ay * along + uy * up))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn a_shape_holds_what_is_inside() {
        let ring = |points: &[Point]| points.to_vec();
        let square = ring(&[(0.0, 0.0), (4.0, 0.0), (4.0, 4.0), (0.0, 4.0)]);
        let inner = ring(&[(1.0, 1.0), (1.0, 3.0), (3.0, 3.0), (3.0, 1.0)]);
        assert!(matches!(
            Shape::of(vec![square.clone()], Rule::NonZero),
            Shape::Box([0.0, 0.0, 4.0, 4.0])
        ));
        let both = |rule| Shape::of(vec![square.clone(), inner.clone()], rule);
        assert!(both(Rule::NonZero).holds((0.5, 2.0)));
        assert!(!both(Rule::NonZero).holds((2.0, 2.0)));
        assert!(!both(Rule::EvenOdd).holds((2.0, 2.0)));
        assert!(both(Rule::Any).holds((2.0, 2.0)));
        assert!(!both(Rule::Any).holds((5.0, 2.0)));
    }

    #[test]
    fn a_pen_covers_the_width_of_its_line() {
        let mut path = Path::default();
        path.start((0.0, 0.0)).unwrap();
        path.line((10.0, 0.0)).unwrap();
        let line = path.stroked(4.0, false);
        assert!(line.holds((5.0, 1.9)) && !line.holds((5.0, 2.1)));
        assert!(!line.holds((11.0, 0.0)));
        assert!(path.stroked(4.0, true).holds((11.0, 0.0)));
    }
}
