//! The drawing steps of a page: which text stands where.

use std::collections::BTreeMap;
use std::rc::Rc;

use super::file::{Pdf, broken, unsupported};
use super::font::Font;
use super::layout::Piece;
use super::object::{Dict, Lexer, Obj};
use crate::FileFault;

/// `[a b c d e f]` of the PDF specification.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Matrix([f64; 6]);

impl Matrix {
    pub(crate) const ONE: Matrix = Matrix([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);

    fn of(numbers: &[Obj]) -> Option<Matrix> {
        let [a, b, c, d, e, f] = numbers else {
            return None;
        };
        Some(Matrix([
            a.num()?,
            b.num()?,
            c.num()?,
            d.num()?,
            e.num()?,
            f.num()?,
        ]))
    }

    /// First `self`, then `next`.
    fn then(self, next: Matrix) -> Matrix {
        let Matrix([a, b, c, d, e, f]) = self;
        let Matrix([p, q, r, s, t, u]) = next;
        Matrix([
            a * p + b * r,
            a * q + b * s,
            c * p + d * r,
            c * q + d * s,
            e * p + f * r + t,
            e * q + f * s + u,
        ])
    }

    fn moved(x: f64, y: f64) -> Matrix {
        Matrix([1.0, 0.0, 0.0, 1.0, x, y])
    }
}

#[derive(Clone)]
struct State {
    place: Matrix,
    font: Option<Rc<Font>>,
    size: f64,
    letter_gap: f64,
    word_gap: f64,
    stretch: f64,
    leading: f64,
    rise: f64,
    mode: usize,
}

pub(crate) struct Page<'p, 'a> {
    pdf: &'p Pdf<'a>,
    fonts: &'p mut BTreeMap<u32, Rc<Font>>,
    steps: &'p mut usize,
    /// Left, bottom, right, top of what is shown.
    pub shown: [f64; 4],
    pub pieces: Vec<Piece>,
    pub pictures: usize,
    pub drawings: usize,
}

const KNOWN: &[&str] = &[
    "w", "J", "j", "M", "d", "ri", "i", "gs", "m", "l", "c", "v", "y", "h", "re", "n", "W", "W*",
    "CS", "cs", "SC", "SCN", "sc", "scn", "G", "g", "RG", "rg", "K", "k", "MP", "DP", "BMC", "BDC",
    "EMC", "BX", "EX", "d0", "d1",
];
const PAINT: &[&str] = &["S", "s", "f", "F", "f*", "B", "B*", "b", "b*", "sh"];

impl<'p, 'a> Page<'p, 'a> {
    pub(crate) fn new(
        pdf: &'p Pdf<'a>,
        fonts: &'p mut BTreeMap<u32, Rc<Font>>,
        steps: &'p mut usize,
        shown: [f64; 4],
    ) -> Page<'p, 'a> {
        Page {
            pdf,
            fonts,
            steps,
            shown,
            pieces: Vec::new(),
            pictures: 0,
            drawings: 0,
        }
    }

    fn font(&mut self, resources: &Dict, name: &str) -> Result<Rc<Font>, FileFault> {
        let missing = || broken(&format!("the font {name}"));
        let fonts = self.pdf.dict(resources, "Font")?.ok_or_else(missing)?;
        let entry = fonts.get(name).ok_or_else(missing)?;
        if let Obj::Ref(number) = entry
            && let Some(font) = self.fonts.get(number)
        {
            return Ok(Rc::clone(font));
        }
        let Obj::Dict(dict) = self.pdf.see(entry)? else {
            return Err(missing());
        };
        let font = Rc::new(Font::load(self.pdf, &dict)?);
        if let Obj::Ref(number) = entry {
            self.fonts.insert(*number, Rc::clone(&font));
        }
        Ok(font)
    }

    pub(crate) fn draw(
        &mut self,
        steps: &[u8],
        resources: &Dict,
        place: Matrix,
        depth: usize,
    ) -> Result<(), FileFault> {
        if depth > 16 {
            return Err(unsupported("drawings inside each other"));
        }
        let mut state = State {
            place,
            font: None,
            size: 0.0,
            letter_gap: 0.0,
            word_gap: 0.0,
            stretch: 1.0,
            leading: 0.0,
            rise: 0.0,
            mode: 0,
        };
        let mut fonts: BTreeMap<String, Rc<Font>> = BTreeMap::new();
        let mut kept: Vec<State> = Vec::new();
        let (mut line, mut text) = (Matrix::ONE, Matrix::ONE);
        let mut lexer = Lexer::new(steps, 0);
        let mut held: Vec<Obj> = Vec::new();
        while !lexer.at_end() {
            let object = lexer.next().ok_or_else(|| broken("a drawing step"))?;
            let Obj::Op(op) = &object else {
                if held.len() > 100_000 {
                    return Err(broken("a drawing step"));
                }
                held.push(object);
                continue;
            };
            *self.steps = self
                .steps
                .checked_sub(1)
                .ok_or_else(|| FileFault::too_large("the PDF has too many drawing steps"))?;
            let bad = || broken(&format!("the drawing step {op}"));
            let number = |at: usize| held.get(at).and_then(Obj::num).ok_or_else(bad);
            let string = |at: usize| match held.get(at) {
                Some(Obj::Str(text)) => Ok(text.as_slice()),
                _ => Err(bad()),
            };
            match op.as_str() {
                "q" => {
                    if kept.len() > 1_000 {
                        return Err(bad());
                    }
                    kept.push(state.clone());
                }
                "Q" => {
                    if let Some(before) = kept.pop() {
                        state = before;
                    }
                }
                "cm" => state.place = Matrix::of(&held).ok_or_else(bad)?.then(state.place),
                "BT" => (line, text) = (Matrix::ONE, Matrix::ONE),
                "ET" => {}
                "Tf" => {
                    let name = held.first().and_then(Obj::name).ok_or_else(bad)?;
                    state.size = number(1)?;
                    let font = match fonts.get(name) {
                        Some(font) => Rc::clone(font),
                        None => self.font(resources, name)?,
                    };
                    fonts.insert(name.to_owned(), Rc::clone(&font));
                    state.font = Some(font);
                }
                "Tc" => state.letter_gap = number(0)?,
                "Tw" => state.word_gap = number(0)?,
                "Tz" => state.stretch = number(0)? / 100.0,
                "TL" => state.leading = number(0)?,
                "Ts" => state.rise = number(0)?,
                "Tr" => state.mode = held.first().and_then(Obj::count).ok_or_else(bad)?,
                "Td" | "TD" => {
                    if op == "TD" {
                        state.leading = -number(1)?;
                    }
                    line = Matrix::moved(number(0)?, number(1)?).then(line);
                    text = line;
                }
                "Tm" => {
                    line = Matrix::of(&held).ok_or_else(bad)?;
                    text = line;
                }
                "T*" => {
                    line = Matrix::moved(0.0, -state.leading).then(line);
                    text = line;
                }
                "Tj" => {
                    let one = [Obj::Str(string(0)?.to_vec())];
                    self.show(&one, &state, &mut text)?;
                }
                "TJ" => match held.first() {
                    Some(Obj::Arr(items)) => self.show(items, &state, &mut text)?,
                    _ => return Err(bad()),
                },
                "'" | "\"" => {
                    let last = usize::from(op == "\"").saturating_mul(2);
                    if last == 2 {
                        state.word_gap = number(0)?;
                        state.letter_gap = number(1)?;
                    }
                    line = Matrix::moved(0.0, -state.leading).then(line);
                    text = line;
                    let one = [Obj::Str(string(last)?.to_vec())];
                    self.show(&one, &state, &mut text)?;
                }
                "Do" => {
                    let name = held.first().and_then(Obj::name).ok_or_else(bad)?;
                    self.form(name, resources, state.place, depth)?;
                }
                "BI" => {
                    self.pictures = self.pictures.saturating_add(1);
                    skip_picture(&mut lexer).ok_or_else(bad)?;
                }
                op if PAINT.contains(&op) => self.drawings = self.drawings.saturating_add(1),
                op if KNOWN.contains(&op) => {}
                _ => return Err(bad()),
            }
            held.clear();
        }
        Ok(())
    }

    fn form(
        &mut self,
        name: &str,
        resources: &Dict,
        place: Matrix,
        depth: usize,
    ) -> Result<(), FileFault> {
        let missing = || broken(&format!("the drawing {name}"));
        let forms = self.pdf.dict(resources, "XObject")?.ok_or_else(missing)?;
        let form = forms.get(name).ok_or_else(missing)?;
        let stream = self.pdf.stream(form)?.ok_or_else(missing)?;
        match self.pdf.get(&stream.dict, "Subtype")?.name() {
            Some("Image") => {
                self.pictures = self.pictures.saturating_add(1);
                Ok(())
            }
            Some("Form") => {
                let own = self.pdf.dict(&stream.dict, "Resources")?;
                let matrix = self.pdf.list(&stream.dict, "Matrix")?;
                let matrix = if matrix.is_empty() {
                    Matrix::ONE
                } else {
                    Matrix::of(&matrix).ok_or_else(missing)?
                };
                let steps = self.pdf.unpack(&stream)?;
                self.draw(
                    &steps,
                    own.as_ref().unwrap_or(resources),
                    matrix.then(place),
                    depth.saturating_add(1),
                )
            }
            _ => Err(missing()),
        }
    }

    fn show(&mut self, items: &[Obj], state: &State, text: &mut Matrix) -> Result<(), FileFault> {
        let mut piece: Option<Piece> = None;
        for item in items {
            let string = match item {
                Obj::Num(n) => {
                    let x = -n / 1000.0 * state.size * state.stretch;
                    *text = Matrix::moved(x, 0.0).then(*text);
                    continue;
                }
                Obj::Str(string) => string,
                _ => return Err(broken("a text")),
            };
            let font = state
                .font
                .as_ref()
                .ok_or_else(|| broken("a text without a font"))?;
            for glyph in font.glyphs(string)? {
                let whole = Matrix([
                    state.size * state.stretch,
                    0.0,
                    0.0,
                    state.size,
                    0.0,
                    state.rise,
                ])
                .then(*text)
                .then(state.place);
                let mut step = glyph.width * state.size + state.letter_gap;
                if glyph.is_space_code {
                    step += state.word_gap;
                }
                *text = Matrix::moved(step * state.stretch, 0.0).then(*text);
                let letters = glyph.letters;
                let Matrix([a, b, c, d, x, y]) = whole;
                let spread = if state.size == 0.0 {
                    0.0
                } else {
                    state.letter_gap / state.size
                };
                let width = glyph.width + spread;
                let placed = Piece::new(&letters, (x, y), (a, b), (c, d), width);
                if !letters.trim().is_empty() && !self.is_visible(&placed, state.mode) {
                    return Err(FileFault::new("pdf_hidden_text", ""));
                }
                match &mut piece {
                    Some(piece) => piece.add(placed),
                    None => piece = Some(placed),
                }
            }
        }
        self.pieces.extend(piece);
        Ok(())
    }

    fn is_visible(&self, piece: &Piece, mode: usize) -> bool {
        let [left, bottom, right, top] = self.shown;
        let (x, y) = piece.start;
        mode != 3
            && mode != 7
            && piece.size >= 1.0
            && (left - 1.0..=right + 1.0).contains(&x)
            && (bottom - 1.0..=top + 1.0).contains(&y)
    }
}

/// Goes past a picture that stands among the drawing steps.
fn skip_picture(lexer: &mut Lexer<'_>) -> Option<()> {
    while !lexer.next()?.is_op("ID") {}
    let is_gap = |b: Option<&u8>| b.is_none_or(|b| matches!(b, 0 | 9 | 10 | 12 | 13 | 32));
    let mut from = lexer.at;
    loop {
        let at = crate::bytes::find(lexer.bytes, b"EI", from)?;
        let after = at.checked_add(2)?;
        if is_gap(lexer.bytes.get(at.checked_sub(1)?)) && is_gap(lexer.bytes.get(after)) {
            lexer.at = after;
            return Some(());
        }
        from = at.checked_add(1)?;
    }
}
