//! The drawing steps of a page: which text stands where.

use std::collections::BTreeMap;
use std::rc::Rc;

use super::file::{Pdf, broken, unsupported};
use super::font::{Drawn, Font, Glyph};
use super::layout::Piece;
use super::object::{Dict, Lexer, Obj};
use super::paint::{Ink, Pattern, Space, Tint, gradient, pattern};
use super::seen::{
    Blend, Clip, EVERYWHERE, Frame, Letter, Mark, Paint, Path, Pictures, Point, Rule, Scene, Shape,
};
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

    fn point(self, (x, y): Point) -> Point {
        let Matrix([a, b, c, d, e, f]) = self;
        (x * a + y * c + e, x * b + y * d + f)
    }

    /// The box as it stands after the matrix.
    fn area(self, [left, bottom, right, top]: Frame) -> Shape {
        let corners = [(left, bottom), (right, bottom), (right, top), (left, top)];
        let ring = corners.map(|corner| self.point(corner)).to_vec();
        Shape::of(vec![ring], Rule::NonZero)
    }

    /// Whether it shows things as a mirror does.
    fn is_mirror(self) -> bool {
        let Matrix([a, b, c, d, _, _]) = self;
        a * d - b * c < 0.0
    }

    /// How much longer lines become, on the average of all directions.
    fn scale(self) -> f64 {
        let Matrix([a, b, c, d, _, _]) = self;
        (a * d - b * c).abs().sqrt()
    }
}

/// One of the two colours of a state, for areas or for lines.
#[derive(Clone)]
struct Pen {
    space: Rc<Space>,
    ink: Ink,
    alpha: f64,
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
    fill: Pen,
    line: Pen,
    /// What is left of the colours of the drawing that this one stands in.
    share: f64,
    blend: Blend,
    is_masked: bool,
    clip: Rc<Clip>,
    width: f64,
    is_dashed: bool,
    is_long: bool,
}

impl State {
    fn new(place: Matrix) -> State {
        let pen = Pen {
            space: Rc::new(Space::Gray),
            ink: Ink::BLACK,
            alpha: 1.0,
        };
        State {
            place,
            font: None,
            size: 0.0,
            letter_gap: 0.0,
            word_gap: 0.0,
            stretch: 1.0,
            leading: 0.0,
            rise: 0.0,
            mode: 0,
            fill: pen.clone(),
            line: pen,
            share: 1.0,
            blend: Blend::Normal,
            is_masked: false,
            clip: Rc::new(Clip::NONE),
            width: 1.0,
            is_dashed: false,
            is_long: false,
        }
    }

    fn paint(&self, pen: &Pen) -> Paint {
        Paint {
            ink: pen.ink,
            alpha: (pen.alpha * self.share).clamp(0.0, 1.0),
            blend: self.blend,
            is_masked: self.is_masked,
        }
    }

    /// What a dictionary of settings changes.
    fn set(&mut self, pdf: &Pdf<'_>, settings: &Dict) -> Result<(), FileFault> {
        if settings.contains_key("Font") {
            return Err(unsupported("a font among other settings"));
        }
        let number = |name: &str| pdf.get(settings, name).map(|found| found.num());
        if let Some(alpha) = number("ca")? {
            self.fill.alpha = alpha;
        }
        if let Some(alpha) = number("CA")? {
            self.line.alpha = alpha;
        }
        if let Some(width) = number("LW")? {
            self.width = width;
        }
        if let Some(cap) = number("LC")? {
            self.is_long = cap != 0.0;
        }
        if let Some(Obj::Arr(dashes)) = pdf.list(settings, "D")?.first() {
            self.is_dashed = !dashes.is_empty();
        }
        let blend = match pdf.get(settings, "BM")? {
            Obj::Arr(names) => names.first().map_or(Ok(Obj::Null), |name| pdf.see(name))?,
            blend => blend,
        };
        self.blend = match blend.name() {
            Some("Normal" | "Compatible") => Blend::Normal,
            Some("Multiply") => Blend::Multiply,
            Some(_) => Blend::Other,
            None => self.blend,
        };
        match pdf.get(settings, "SMask")? {
            Obj::Null => {}
            Obj::Name(_) => self.is_masked = false,
            _ => self.is_masked = true,
        }
        Ok(())
    }
}

/// The colours and settings that the resources of a drawing name.
struct Named {
    spaces: Dict,
    patterns: Dict,
    shadings: Dict,
    settings: Dict,
    known: BTreeMap<String, Rc<Space>>,
    inks: BTreeMap<(bool, String), Ink>,
}

impl Named {
    fn of(pdf: &Pdf<'_>, resources: &Dict) -> Result<Named, FileFault> {
        let all = |name: &str| pdf.dict(resources, name).map(Option::unwrap_or_default);
        Ok(Named {
            spaces: all("ColorSpace")?,
            patterns: all("Pattern")?,
            shadings: all("Shading")?,
            settings: all("ExtGState")?,
            known: BTreeMap::new(),
            inks: BTreeMap::new(),
        })
    }

    fn space(&mut self, pdf: &Pdf<'_>, name: &str) -> Result<Rc<Space>, FileFault> {
        if let Some(space) = self.known.get(name) {
            return Ok(Rc::clone(space));
        }
        let object = Obj::Name(name.to_owned());
        let space = Rc::new(Space::load(pdf, &self.spaces, &object, 0)?);
        self.known.insert(name.to_owned(), Rc::clone(&space));
        Ok(space)
    }
}

pub(crate) struct Page<'p, 'a> {
    pdf: &'p Pdf<'a>,
    fonts: &'p mut BTreeMap<u32, Rc<Font>>,
    steps: &'p mut usize,
    /// Left, bottom, right, top of what is shown.
    shown: Frame,
    /// Text smaller than this is not seen as text.
    least: f64,
    pub pieces: Vec<Piece>,
    pub pictures: usize,
    pub drawings: usize,
    path: Path,
    /// The rule by which the path cuts out what comes after it.
    cut: Option<Rule>,
    scene: Scene,
    /// How many letters were shown.
    letters: usize,
}

/// Steps that a letter counts for when its drawing names resources.
const NAMED_LETTER: usize = 100;

const KNOWN: &[&str] = &[
    "j", "M", "ri", "i", "MP", "DP", "BMC", "EMC", "BX", "EX", "d0",
];
const PATH: &[&str] = &["m", "l", "c", "v", "y", "h", "re"];
const PAINT: &[&str] = &["S", "s", "f", "F", "f*", "B", "B*", "b", "b*", "n"];
const COLOR: &[&str] = &[
    "CS", "cs", "SC", "SCN", "sc", "scn", "G", "g", "RG", "rg", "K", "k",
];

impl<'p, 'a> Page<'p, 'a> {
    pub(crate) fn new(
        pdf: &'p Pdf<'a>,
        fonts: &'p mut BTreeMap<u32, Rc<Font>>,
        steps: &'p mut usize,
        shown: Frame,
        unit: f64,
    ) -> Page<'p, 'a> {
        Page {
            pdf,
            fonts,
            steps,
            shown,
            least: 2.0 / unit,
            pieces: Vec::new(),
            pictures: 0,
            drawings: 0,
            path: Path::default(),
            cut: None,
            scene: Scene::default(),
            letters: 0,
        }
    }

    pub(crate) fn whole(&mut self, steps: &[u8], resources: &Dict) -> Result<(), FileFault> {
        let mut state = State::new(Matrix::ONE);
        state.clip = Rc::new(state.clip.within(Shape::Box(self.shown))?);
        self.draw(steps, resources, state, 0)
    }

    /// Refuses the page when a person does not see a part of its text, or sees
    /// more of it. `upright` is the direction of its text in quarters of a
    /// circle, `left` is how much may still be compared.
    pub(crate) fn judge(&self, upright: u8, left: &mut usize) -> Result<Pictures, FileFault> {
        self.scene.judge(self.shown, upright, left)
    }

    /// Refuses what stands on a layer that its members hide. All layers of the
    /// file are shown when a page is read.
    fn layer(&self, layer: &Obj) -> Result<(), FileFault> {
        let Obj::Dict(layer) = self.pdf.see(layer)? else {
            return Ok(());
        };
        let when = self.pdf.get(&layer, "P")?;
        if matches!(when.name(), Some("AllOff" | "AnyOff")) || layer.contains_key("VE") {
            return Err(FileFault::new("pdf_hidden_text", ""));
        }
        Ok(())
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

    fn draw(
        &mut self,
        steps: &[u8],
        resources: &Dict,
        mut state: State,
        depth: usize,
    ) -> Result<(), FileFault> {
        if depth > 16 {
            return Err(unsupported("drawings inside each other"));
        }
        let mut named = Named::of(self.pdf, resources)?;
        let mut fonts: BTreeMap<String, Rc<Font>> = BTreeMap::new();
        let mut kept: Vec<State> = Vec::new();
        let (mut line, mut text) = (Matrix::ONE, Matrix::ONE);
        let mut lexer = Lexer::new(steps, 0);
        let mut held: Vec<Obj> = Vec::new();
        let mut has_one_color = false;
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
                    self.form(name, resources, &state, depth)?;
                }
                "BI" => {
                    self.pictures = self.pictures.saturating_add(1);
                    skip_picture(&mut lexer).ok_or_else(bad)?;
                    self.picture(&state)?;
                }
                "w" => state.width = number(0)?,
                "J" => state.is_long = number(0)? != 0.0,
                "d" => {
                    let is_line = matches!(held.first(), Some(Obj::Arr(gaps)) if gaps.is_empty());
                    state.is_dashed = !is_line;
                }
                "gs" => {
                    let name = held.first().and_then(Obj::name).ok_or_else(bad)?;
                    if let Some(settings) = named.settings.get(name)
                        && let Obj::Dict(settings) = self.pdf.see(settings)?
                    {
                        state.set(self.pdf, &settings)?;
                    }
                }
                "W" => self.cut = Some(Rule::NonZero),
                "W*" => self.cut = Some(Rule::EvenOdd),
                "sh" => {
                    self.drawings = self.drawings.saturating_add(1);
                    let name = held.first().and_then(Obj::name).ok_or_else(bad)?;
                    let key = (true, name.to_owned());
                    let ink = match named.inks.get(&key) {
                        Some(ink) => *ink,
                        None => match named.shadings.get(name).map(|one| self.pdf.see(one)) {
                            Some(shading) => match shading? {
                                Obj::Dict(dict) => gradient(self.pdf, &named.spaces, &dict)?,
                                _ => Ink::unknown(),
                            },
                            None => Ink::unknown(),
                        },
                    };
                    named.inks.insert(key, ink);
                    let pen = Pen {
                        ink,
                        ..state.fill.clone()
                    };
                    let paint = Some(state.paint(&pen));
                    self.scene.add(Shape::Box(EVERYWHERE), &state.clip, paint)?;
                }
                "BDC" => match (held.first().and_then(Obj::name), held.get(1)) {
                    (Some("OC"), Some(Obj::Name(name))) => {
                        let layers = self.pdf.dict(resources, "Properties")?;
                        if let Some(layer) = layers.as_ref().and_then(|all| all.get(name)) {
                            self.layer(layer)?;
                        }
                    }
                    (Some("OC"), Some(layer)) => self.layer(layer)?,
                    _ => {}
                },
                "d1" => has_one_color = true,
                op if PATH.contains(&op) => {
                    let numbers: Vec<f64> = held.iter().filter_map(Obj::num).collect();
                    self.trace(op, &numbers, state.place)?.ok_or_else(bad)?;
                }
                op if PAINT.contains(&op) => self.paint(op, &mut state)?,
                op if has_one_color && COLOR.contains(&op) => {}
                op if COLOR.contains(&op) => self.color(op, &held, &mut state, &mut named)?,
                op if KNOWN.contains(&op) => {}
                _ => return Err(bad()),
            }
            held.clear();
        }
        Ok(())
    }

    /// One step of a path. None when it has the wrong numbers.
    fn trace(&mut self, op: &str, numbers: &[f64], place: Matrix) -> Result<Option<()>, FileFault> {
        let at = |x: &f64, y: &f64| place.point((*x, *y));
        match (op, numbers) {
            ("m", [x, y]) => self.path.start(at(x, y))?,
            ("l", [x, y]) => self.path.line(at(x, y))?,
            ("c", [a, b, c, d, x, y]) => self.path.curve(at(a, b), at(c, d), at(x, y))?,
            ("v", [c, d, x, y]) => {
                let start = self.path.end();
                self.path.curve(start, at(c, d), at(x, y))?;
            }
            ("y", [a, b, x, y]) => self.path.curve(at(a, b), at(x, y), at(x, y))?,
            ("h", _) => self.path.close()?,
            ("re", [x, y, width, height]) => {
                self.path.start(at(x, y))?;
                self.path.line(at(&(x + width), y))?;
                self.path.line(at(&(x + width), &(y + height)))?;
                self.path.line(at(x, &(y + height)))?;
                self.path.close()?;
            }
            _ => return Ok(None),
        }
        Ok(Some(()))
    }

    /// Paints the path and cuts by it, as the step says, and forgets it.
    fn paint(&mut self, op: &str, state: &mut State) -> Result<(), FileFault> {
        if op != "n" {
            self.drawings = self.drawings.saturating_add(1);
        }
        if matches!(op, "s" | "b" | "b*") {
            self.path.close()?;
        }
        let path = std::mem::take(&mut self.path);
        let rule = if op.ends_with('*') {
            Rule::EvenOdd
        } else {
            Rule::NonZero
        };
        if !matches!(op, "S" | "s" | "n") {
            let paint = state.paint(&state.fill);
            self.scene
                .add(path.filled(rule), &state.clip, Some(paint))?;
        }
        if !matches!(op, "f" | "F" | "f*" | "n") {
            let mut paint = state.paint(&state.line);
            paint.is_masked |= state.is_dashed;
            let shape = path.stroked(state.width * state.place.scale(), state.is_long);
            self.scene.add(shape, &state.clip, Some(paint))?;
        }
        if let Some(rule) = self.cut.take() {
            state.clip = Rc::new(state.clip.within(path.filled(rule))?);
        }
        Ok(())
    }

    fn color(
        &mut self,
        op: &str,
        held: &[Obj],
        state: &mut State,
        named: &mut Named,
    ) -> Result<(), FileFault> {
        let pen = if op.starts_with(char::is_lowercase) {
            &mut state.fill
        } else {
            &mut state.line
        };
        let parts: Vec<f64> = held.iter().filter_map(Obj::num).collect();
        let name = held.last().and_then(Obj::name);
        let space = match op {
            "g" | "G" => Some("DeviceGray"),
            "rg" | "RG" => Some("DeviceRGB"),
            "k" | "K" => Some("DeviceCMYK"),
            "cs" | "CS" => Some(name.unwrap_or_default()),
            _ => None,
        };
        if let Some(space) = space {
            pen.space = named.space(self.pdf, space)?;
        }
        if matches!(op, "cs" | "CS") {
            pen.ink = Ink::whole(pen.space.first());
            return Ok(());
        }
        let (Space::Pattern, Some(name)) = (&*pen.space, name) else {
            pen.ink = Ink::whole(pen.space.tint(&parts));
            return Ok(());
        };
        let key = (false, name.to_owned());
        pen.ink = match named.inks.get(&key) {
            Some(ink) => *ink,
            None => match pattern(self.pdf, &named.spaces, &named.patterns, name)? {
                Pattern::Ink(ink) => ink,
                Pattern::Picture => {
                    self.pictures = self.pictures.saturating_add(1);
                    Ink::unknown()
                }
                Pattern::Text => return Err(unsupported("a pattern that may hold text")),
            },
        };
        named.inks.insert(key, pen.ink);
        Ok(())
    }

    fn picture(&mut self, state: &State) -> Result<(), FileFault> {
        let square = state.place.area([0.0, 0.0, 1.0, 1.0]);
        let paint = self.scene.owner.map(|_| {
            state.paint(&Pen {
                ink: Ink::unknown(),
                ..state.fill.clone()
            })
        });
        self.scene.add(square, &state.clip, paint)
    }

    fn form(
        &mut self,
        name: &str,
        resources: &Dict,
        state: &State,
        depth: usize,
    ) -> Result<(), FileFault> {
        let missing = || broken(&format!("the drawing {name}"));
        let forms = self.pdf.dict(resources, "XObject")?.ok_or_else(missing)?;
        let form = forms.get(name).ok_or_else(missing)?;
        let stream = self.pdf.stream(form)?.ok_or_else(missing)?;
        if let Some(layer) = stream.dict.get("OC") {
            self.layer(layer)?;
        }
        match self.pdf.get(&stream.dict, "Subtype")?.name() {
            Some("Image") => {
                self.pictures = self.pictures.saturating_add(1);
                self.picture(state)
            }
            Some("Form") => {
                let own = self.pdf.dict(&stream.dict, "Resources")?;
                let matrix = self.pdf.list(&stream.dict, "Matrix")?;
                let matrix = if matrix.is_empty() {
                    Matrix::ONE
                } else {
                    Matrix::of(&matrix).ok_or_else(missing)?
                };
                let mut inner = state.clone();
                inner.place = matrix.then(state.place);
                let frame = self.pdf.list(&stream.dict, "BBox")?;
                let frame: Vec<f64> = frame.iter().filter_map(Obj::num).collect();
                if let [a, b, c, d] = frame.as_slice() {
                    let shape = inner
                        .place
                        .area([a.min(*c), b.min(*d), a.max(*c), b.max(*d)]);
                    inner.clip = Rc::new(state.clip.within(shape)?);
                }
                if self.pdf.dict(&stream.dict, "Group")?.is_some() {
                    inner.share = state.share * state.fill.alpha;
                    inner.fill.alpha = 1.0;
                    inner.line.alpha = 1.0;
                    inner.is_masked |= state.blend != Blend::Normal;
                    inner.blend = Blend::Normal;
                }
                let steps = self.pdf.unpack(&stream)?;
                self.draw(
                    &steps,
                    own.as_ref().unwrap_or(resources),
                    inner,
                    depth.saturating_add(1),
                )
            }
            _ => Err(missing()),
        }
    }

    /// Paints what a letter covers when that is known: a letter that is a
    /// drawing of its own, or a block. Says whether something was painted.
    fn cover(
        &mut self,
        glyph: &Glyph,
        font: &Font,
        whole: Matrix,
        paints: &[Paint],
        state: &State,
    ) -> Result<bool, FileFault> {
        let before = self.scene.count();
        self.scene.owner = Some(self.letters);
        if let Some(sign) = &glyph.sign {
            let cost = if sign.is_named { NAMED_LETTER } else { 1 };
            *self.steps = self
                .steps
                .checked_sub(cost)
                .ok_or_else(|| FileFault::too_large("the PDF has too many drawing steps"))?;
            let mut inner = state.clone();
            inner.place = Matrix(font.matrix).then(whole);
            let counts = (self.pictures, self.drawings);
            let empty = Dict::new();
            let resources = if sign.is_named {
                &font.resources
            } else {
                &empty
            };
            self.draw(&sign.steps, resources, inner, 8)?;
            (self.pictures, self.drawings) = counts;
        } else if glyph.letters.chars().any(is_block) {
            for paint in paints {
                let block = whole.area([0.0, -0.2, glyph.width, 0.8]);
                self.scene.add(block, &state.clip, Some(*paint))?;
            }
        }
        self.scene.owner = None;
        Ok(self.scene.count() > before)
    }

    fn show(&mut self, items: &[Obj], state: &State, text: &mut Matrix) -> Result<(), FileFault> {
        if self.scene.owner.is_some() {
            return Err(unsupported("letters that are drawn with other letters"));
        }
        let order = self.scene.count();
        let mut piece: Option<Piece> = None;
        let mut letters: Vec<Letter> = Vec::new();
        let mut paints = Vec::new();
        if matches!(state.mode, 0 | 2) {
            paints.push(state.paint(&state.fill));
        }
        if matches!(state.mode, 1 | 2) {
            paints.push(state.paint(&state.line));
        }
        if matches!(state.mode, 4..=6) {
            return Err(unsupported("text that drawings are cut out by"));
        }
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
                let Matrix([a, b, c, d, x, y]) = whole;
                let spread = if state.size == 0.0 {
                    0.0
                } else {
                    state.letter_gap / state.size
                };
                let width = glyph.width + if spread > 1.0 { 0.0 } else { spread.max(0.0) };
                let is_seen = self.cover(&glyph, font, whole, &paints, state)?;
                let is_blank = glyph.letters.trim().is_empty();
                if is_blank && glyph.sign.is_some() && is_seen {
                    return Err(FileFault::new("pdf_letters", "a space that is a drawing"));
                }
                let placed = Piece::new(&glyph.letters, (x, y), (a, b), (c, d), width);
                if !is_blank {
                    let drawn = glyph.sign.as_ref().map(|sign| sign.drawn);
                    let least = if drawn.is_some() {
                        self.least / 2.0
                    } else {
                        self.least
                    };
                    if a.hypot(b) < self.least / 2.0
                        || placed.size < least
                        || (drawn.is_some() && !is_seen)
                        || drawn == Some(Drawn::Nothing)
                        || matches!(state.mode, 3 | 7)
                    {
                        return Err(FileFault::new("pdf_hidden_text", ""));
                    }
                    let own = Matrix(font.matrix).then(whole);
                    if own.is_mirror() {
                        return Err(unsupported("text as in a mirror"));
                    }
                    if drawn == Some(Drawn::InOwnColors) {
                        paints = vec![state.paint(&Pen {
                            ink: Ink::whole(Tint::ANY),
                            ..state.fill.clone()
                        })];
                    }
                    let width = glyph.width.max(0.2);
                    let up = if whole.is_mirror() { (-c, -d) } else { (c, d) };
                    letters.push(Letter {
                        at: (x, y),
                        along: (a * width, b * width),
                        up,
                        mark: Mark::of(&glyph.letters),
                        number: self.letters,
                    });
                }
                self.letters = self.letters.saturating_add(1);
                match &mut piece {
                    Some(piece) if piece.goes_on(&placed) => piece.add(placed),
                    _ => self.pieces.extend(piece.replace(placed)),
                }
            }
        }
        self.pieces.extend(piece);
        self.scene.show(order, letters, &state.clip, paints);
        Ok(())
    }
}

/// A letter that fills its whole place.
fn is_block(letter: char) -> bool {
    matches!(
        letter,
        '\u{2580}'..='\u{2590}' | '\u{2594}'..='\u{259f}' | '\u{25a0}' | '\u{25ac}' | '\u{25ae}' | '\u{25fc}' | '\u{2b1b}'
    )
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
