//! The colours of a PDF as a person sees them. A colour that is not known
//! exactly is a range, and a range is never taken for one colour.

use super::file::Pdf;
use super::object::{Dict, Obj};
use crate::FileFault;

/// Two colours look the same when they are this close in lightness, from 0 to
/// 100, and in each of red, green and blue, in parts.
const ALIKE_LIGHT: f64 = 10.0;
const ALIKE_PART: f64 = 0.25;
const DEPTH: usize = 8;

/// The lowest and the highest red, green and blue that a colour may have.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Tint {
    low: [f64; 3],
    high: [f64; 3],
}

fn both(a: [f64; 3], b: [f64; 3], with: impl Fn(f64, f64) -> f64) -> [f64; 3] {
    let ([a, b, c], [p, q, r]) = (a, b);
    [with(a, p), with(b, q), with(c, r)]
}

/// How light a person sees a colour, from 0 to 100. More of any part is never
/// darker.
fn lightness(color: [f64; 3]) -> f64 {
    let [red, green, blue] = color.map(|part| {
        if part <= 0.040_45 {
            part / 12.92
        } else {
            ((part + 0.055) / 1.055).powf(2.4)
        }
    });
    let light = 0.2126 * red + 0.7152 * green + 0.0722 * blue;
    if light <= 0.008_856 {
        light * 903.3
    } else {
        116.0 * light.cbrt() - 16.0
    }
}

impl Tint {
    pub(crate) const WHITE: Tint = Tint::one([1.0; 3]);
    pub(crate) const BLACK: Tint = Tint::one([0.0; 3]);
    /// Any colour at all.
    pub(crate) const ANY: Tint = Tint {
        low: [0.0; 3],
        high: [1.0; 3],
    };

    const fn one(color: [f64; 3]) -> Tint {
        Tint {
            low: color,
            high: color,
        }
    }

    pub(crate) fn is_exact(self) -> bool {
        self.low == self.high
    }

    pub(crate) fn or(self, other: Tint) -> Tint {
        Tint {
            low: both(self.low, other.low, f64::min),
            high: both(self.high, other.high, f64::max),
        }
    }

    /// This colour laid over `below`; `share` is how much of it is seen.
    pub(crate) fn over(self, below: Tint, share: f64) -> Tint {
        let mix = |top: f64, low: f64| top * share + low * (1.0 - share);
        Tint {
            low: both(self.low, below.low, mix),
            high: both(self.high, below.high, mix),
        }
    }

    pub(crate) fn times(self, other: Tint) -> Tint {
        Tint {
            low: both(self.low, other.low, |a, b| a * b),
            high: both(self.high, other.high, |a, b| a * b),
        }
    }

    pub(crate) fn may_equal(self, other: Tint) -> bool {
        let apart = |low: [f64; 3], high: [f64; 3]| {
            let gaps = both(low, high, |low, high| low - high);
            gaps.iter().any(|gap| *gap > ALIKE_PART)
                || lightness(low) - lightness(high) > ALIKE_LIGHT
        };
        !apart(self.low, other.high) && !apart(other.low, self.high)
    }
}

/// What an area or a letter is filled with.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Ink {
    pub tint: Tint,
    /// It covers the area without gaps.
    pub is_whole: bool,
}

impl Ink {
    pub(crate) const BLACK: Ink = Ink::whole(Tint::BLACK);

    pub(crate) const fn whole(tint: Tint) -> Ink {
        Ink {
            tint,
            is_whole: true,
        }
    }

    pub(crate) const fn unknown() -> Ink {
        Ink {
            tint: Tint::ANY,
            is_whole: false,
        }
    }
}

/// What the numbers of a colour mean.
#[derive(Debug)]
pub(crate) enum Space {
    Gray,
    Rgb,
    Cmyk,
    Lab {
        white: [f64; 3],
    },
    Indexed {
        base: Box<Space>,
        table: Vec<u8>,
    },
    /// Inks of their own, with the function that gives a usual colour.
    Inks {
        count: usize,
        base: Box<Space>,
        function: Function,
    },
    Pattern,
    Unknown,
}

fn numbers(list: &[Obj]) -> Vec<f64> {
    list.iter().filter_map(Obj::num).collect()
}

impl Space {
    pub(crate) fn load(
        pdf: &Pdf<'_>,
        named: &Dict,
        object: &Obj,
        depth: usize,
    ) -> Result<Space, FileFault> {
        if depth > DEPTH {
            return Ok(Space::Unknown);
        }
        let next = depth.saturating_add(1);
        let object = pdf.see(object)?;
        let items = match object {
            Obj::Name(name) => {
                return Ok(match name.as_str() {
                    "DeviceGray" | "CalGray" | "G" => Space::Gray,
                    "DeviceRGB" | "CalRGB" | "RGB" => Space::Rgb,
                    "DeviceCMYK" | "CMYK" => Space::Cmyk,
                    "Pattern" => Space::Pattern,
                    name => match named.get(name) {
                        Some(own) => Space::load(pdf, named, own, next)?,
                        None => Space::Unknown,
                    },
                });
            }
            Obj::Arr(items) => items,
            _ => return Ok(Space::Unknown),
        };
        let Some(kind) = items.first().map(|kind| pdf.see(kind)).transpose()? else {
            return Ok(Space::Unknown);
        };
        let at = |place: usize| items.get(place).unwrap_or(&Obj::Null);
        Ok(match kind.name() {
            Some("ICCBased") => {
                let count = match pdf.see(at(1))? {
                    Obj::Dict(profile) => pdf.get(&profile, "N")?.count(),
                    _ => None,
                };
                match count {
                    Some(1) => Space::Gray,
                    Some(3) => Space::Rgb,
                    Some(4) => Space::Cmyk,
                    _ => Space::Unknown,
                }
            }
            Some("Lab") => {
                let white = match pdf.see(at(1))? {
                    Obj::Dict(own) => numbers(&pdf.list(&own, "WhitePoint")?),
                    _ => Vec::new(),
                };
                match white.as_slice() {
                    [x, y, z] => Space::Lab {
                        white: [*x, *y, *z],
                    },
                    _ => Space::Unknown,
                }
            }
            Some("Indexed" | "I") => {
                let table = match pdf.see(at(3))? {
                    Obj::Str(table) => table,
                    _ => match pdf.stream(at(3))? {
                        Some(stream) => pdf.unpack(&stream)?,
                        None => return Ok(Space::Unknown),
                    },
                };
                Space::Indexed {
                    base: Box::new(Space::load(pdf, named, at(1), next)?),
                    table,
                }
            }
            Some("Separation" | "DeviceN") => {
                let names = match pdf.see(at(1))? {
                    Obj::Arr(names) => names,
                    name => vec![name],
                };
                if names.iter().all(|name| name.name() == Some("None")) {
                    return Ok(Space::Unknown);
                }
                Space::Inks {
                    count: names.len(),
                    base: Box::new(Space::load(pdf, named, at(2), next)?),
                    function: Function::load(pdf, at(3), 0)?,
                }
            }
            Some("Pattern") => Space::Pattern,
            Some(_) if items.len() <= 2 => Space::load(pdf, named, &kind, next)?,
            _ => Space::Unknown,
        })
    }

    /// The colour before one is chosen.
    pub(crate) fn first(&self) -> Tint {
        match self {
            Space::Gray | Space::Rgb | Space::Cmyk => Tint::BLACK,
            Space::Lab { .. } => self.tint(&[0.0; 3]),
            Space::Indexed { .. } => self.tint(&[0.0]),
            Space::Inks { count, .. } => self.tint(&vec![1.0; *count]),
            Space::Pattern | Space::Unknown => Tint::ANY,
        }
    }

    pub(crate) fn tint(&self, parts: &[f64]) -> Tint {
        let part = |n: f64| n.clamp(0.0, 1.0);
        match (self, parts) {
            (Space::Gray, [gray]) => Tint::one([part(*gray); 3]),
            (Space::Rgb, [red, green, blue]) => Tint::one([part(*red), part(*green), part(*blue)]),
            (Space::Cmyk, [cyan, magenta, yellow, black]) => {
                let left = |ink: f64| (1.0 - part(ink)) * (1.0 - part(*black));
                Tint::one([left(*cyan), left(*magenta), left(*yellow)])
            }
            (Space::Lab { white }, [light, a, b]) => Tint::one(from_lab(*white, *light, *a, *b)),
            (Space::Indexed { base, table }, [index]) => {
                let index = Obj::Num(index.max(0.0).floor()).count();
                let count = base.count();
                let start = index.and_then(|index| index.checked_mul(count));
                let bytes = start.and_then(|at| table.get(at..at.checked_add(count)?));
                let Some(bytes) = bytes.filter(|_| !matches!(**base, Space::Lab { .. })) else {
                    return Tint::ANY;
                };
                let parts: Vec<f64> = bytes.iter().map(|b| f64::from(*b) / 255.0).collect();
                base.tint(&parts)
            }
            (Space::Inks { base, function, .. }, parts) => match function.at(parts) {
                Some(parts) => base.tint(&parts),
                None => Tint::ANY,
            },
            _ => Tint::ANY,
        }
    }

    fn count(&self) -> usize {
        match self {
            Space::Gray | Space::Indexed { .. } => 1,
            Space::Rgb | Space::Lab { .. } => 3,
            Space::Cmyk => 4,
            Space::Inks { count, .. } => *count,
            Space::Pattern | Space::Unknown => 0,
        }
    }
}

fn from_lab([x, y, z]: [f64; 3], light: f64, a: f64, b: f64) -> [f64; 3] {
    let middle = (light + 16.0) / 116.0;
    let open = |n: f64| {
        if n > 6.0 / 29.0 {
            n.powi(3)
        } else {
            (n - 4.0 / 29.0) * 108.0 / 841.0
        }
    };
    let x = x * open(middle + a / 500.0);
    let y = y * open(middle);
    let z = z * open(middle - b / 200.0);
    let curve = |n: f64| {
        let n = if n <= 0.003_130_8 {
            12.92 * n
        } else {
            1.055 * n.powf(1.0 / 2.4) - 0.055
        };
        n.clamp(0.0, 1.0)
    };
    [
        curve(3.1339 * x - 1.6169 * y - 0.4906 * z),
        curve(-0.9788 * x + 1.9161 * y + 0.0335 * z),
        curve(0.0719 * x - 0.2290 * y + 1.4052 * z),
    ]
}

/// A function of a PDF, as far as colours need it.
#[derive(Debug)]
pub(crate) enum Function {
    /// From the first list to the second.
    Power {
        from: Vec<f64>,
        to: Vec<f64>,
        power: f64,
    },
    /// Functions side by side: where each ends, and what its two ends stand
    /// for in it.
    Row {
        parts: Vec<Function>,
        ends: Vec<f64>,
        codes: Vec<f64>,
        domain: [f64; 2],
    },
    /// Rows of samples for one number, each with one part for each result.
    Samples {
        rows: Vec<Vec<f64>>,
        domain: [f64; 2],
    },
    Unknown,
}

/// The lowest and the highest results.
type Ends = (Vec<f64>, Vec<f64>);

impl Function {
    fn load(pdf: &Pdf<'_>, object: &Obj, depth: usize) -> Result<Function, FileFault> {
        let Obj::Dict(dict) = pdf.see(object)? else {
            return Ok(Function::Unknown);
        };
        let list = |name: &str| pdf.list(&dict, name).map(|list| numbers(&list));
        let or = |list: Vec<f64>, usual: f64| if list.is_empty() { vec![usual] } else { list };
        let domain = match list("Domain")?.as_slice() {
            [low, high] if low < high => [*low, *high],
            _ => return Ok(Function::Unknown),
        };
        Ok(match pdf.get(&dict, "FunctionType")?.count() {
            Some(2) if domain == [0.0, 1.0] => Function::Power {
                from: or(list("C0")?, 0.0),
                to: or(list("C1")?, 1.0),
                power: pdf.get(&dict, "N")?.num().unwrap_or(1.0),
            },
            Some(3) if depth < DEPTH => {
                let Obj::Arr(parts) = pdf.get(&dict, "Functions")? else {
                    return Ok(Function::Unknown);
                };
                let (mut ends, codes) = (list("Bounds")?, list("Encode")?);
                ends.push(domain[1]);
                if parts.len() > 256
                    || ends.len() != parts.len()
                    || codes.len() != parts.len().saturating_mul(2)
                {
                    return Ok(Function::Unknown);
                }
                let next = depth.saturating_add(1);
                let parts = parts.iter().map(|part| Function::load(pdf, part, next));
                Function::Row {
                    parts: parts.collect::<Result<_, _>>()?,
                    ends,
                    codes,
                    domain,
                }
            }
            Some(0) => {
                let range = list("Range")?;
                let decode = list("Decode")?;
                let size = list("Size")?;
                let is_whole = match (size.as_slice(), list("Encode")?.as_slice()) {
                    ([_], []) => true,
                    ([size], [first, last]) => *first == 0.0 && *last == size - 1.0,
                    _ => false,
                };
                let is_plain = is_whole
                    && pdf.get(&dict, "BitsPerSample")?.count() == Some(8)
                    && (decode.is_empty() || decode == range);
                let (pairs, _) = range.as_chunks::<2>();
                match pdf.stream(object)? {
                    Some(stream) if is_plain && !pairs.is_empty() => {
                        let bytes = pdf.unpack(&stream)?;
                        let row = |row: &[u8]| {
                            row.iter()
                                .zip(pairs)
                                .map(|(b, [low, high])| low + (high - low) * f64::from(*b) / 255.0)
                                .collect()
                        };
                        Function::Samples {
                            rows: bytes
                                .chunks_exact(pairs.len())
                                .take(4_096)
                                .map(row)
                                .collect(),
                            domain,
                        }
                    }
                    _ => Function::Unknown,
                }
            }
            _ => Function::Unknown,
        })
    }

    fn at(&self, given: &[f64]) -> Option<Vec<f64>> {
        let [given] = given else {
            return None;
        };
        let between = |a: &[f64], b: &[f64], share: f64| -> Vec<f64> {
            a.iter().zip(b).map(|(a, b)| a + (b - a) * share).collect()
        };
        match self {
            Function::Power { from, to, power } => {
                Some(between(from, to, given.clamp(0.0, 1.0).powf(*power)))
            }
            Function::Row {
                parts,
                ends,
                codes,
                domain: [low, high],
            } => {
                let given = given.clamp(*low, *high);
                let mut start = *low;
                let (codes, _) = codes.as_chunks::<2>();
                for ((part, end), [first, last]) in parts.iter().zip(ends).zip(codes) {
                    if given < *end || *end >= *high {
                        let width = end - start;
                        let share = if width > 0.0 {
                            (given - start) / width
                        } else {
                            0.0
                        };
                        return part.at(&[first + (last - first) * share]);
                    }
                    start = *end;
                }
                None
            }
            Function::Samples {
                rows,
                domain: [low, high],
            } => {
                let share = ((given - low) / (high - low)).clamp(0.0, 1.0);
                let last = u32::try_from(rows.len().checked_sub(1)?).ok()?;
                let place = share * f64::from(last);
                let row = rows.get(Obj::Num(place.floor()).count()?)?;
                let next = rows.get(Obj::Num(place.ceil()).count()?)?;
                Some(between(row, next, place.fract()))
            }
            Function::Unknown => None,
        }
    }

    fn ends(&self) -> Option<Ends> {
        let wider = |(low, high): Ends, (a, b): Ends| -> Ends {
            (
                low.iter().zip(&a).map(|(x, y)| x.min(*y)).collect(),
                high.iter().zip(&b).map(|(x, y)| x.max(*y)).collect(),
            )
        };
        match self {
            Function::Power { from, to, .. } => Some(wider(
                (from.clone(), from.clone()),
                (to.clone(), to.clone()),
            )),
            Function::Row { parts, .. } => {
                let mut all = parts.iter().map(Function::ends);
                let first = all.next()??;
                all.try_fold(first, |found, next| Some(wider(found, next?)))
            }
            Function::Samples { rows, .. } => {
                let mut all = rows.iter().map(|row| (row.clone(), row.clone()));
                let first = all.next()?;
                Some(all.fold(first, wider))
            }
            Function::Unknown => None,
        }
    }
}

/// The colours of a gradient, and whether it covers everything.
pub(crate) fn gradient(pdf: &Pdf<'_>, spaces: &Dict, dict: &Dict) -> Result<Ink, FileFault> {
    let space = Space::load(pdf, spaces, dict.get("ColorSpace").unwrap_or(&Obj::Null), 0)?;
    if !matches!(space, Space::Gray | Space::Rgb | Space::Cmyk) {
        return Ok(Ink::unknown());
    }
    let parts = match dict.get("Function") {
        None => return Ok(Ink::unknown()),
        Some(given) => match pdf.see(given)? {
            Obj::Arr(parts) => parts,
            _ => vec![given.clone()],
        },
    };
    let (mut low, mut high) = (Vec::new(), Vec::new());
    for part in parts.iter().take(4) {
        let Some((from, to)) = Function::load(pdf, part, 0)?.ends() else {
            return Ok(Ink::unknown());
        };
        low.extend(from);
        high.extend(to);
    }
    let is_endless = pdf
        .list(dict, "Extend")?
        .iter()
        .all(|end| *end == Obj::Bool(true))
        && dict.contains_key("Extend");
    let line = numbers(&pdf.list(dict, "Coords")?);
    let has_length = matches!(line.as_slice(), [a, b, c, d] if a != c || b != d);
    Ok(Ink {
        tint: space.tint(&low).or(space.tint(&high)),
        is_whole: is_endless
            && has_length
            && !dict.contains_key("BBox")
            && pdf.get(dict, "ShadingType")?.count() == Some(2),
    })
}

/// What a pattern paints.
pub(crate) enum Pattern {
    Ink(Ink),
    /// It repeats a picture.
    Picture,
    /// It may hold text, which is not read.
    Text,
}

pub(crate) fn pattern(
    pdf: &Pdf<'_>,
    spaces: &Dict,
    patterns: &Dict,
    name: &str,
) -> Result<Pattern, FileFault> {
    let Some(Obj::Dict(dict)) = patterns.get(name).map(|one| pdf.see(one)).transpose()? else {
        return Ok(Pattern::Ink(Ink::unknown()));
    };
    if let Some(shading) = pdf.dict(&dict, "Shading")? {
        return gradient(pdf, spaces, &shading).map(Pattern::Ink);
    }
    let own = pdf.dict(&dict, "Resources")?.unwrap_or_default();
    if pdf
        .dict(&own, "Font")?
        .is_some_and(|fonts| !fonts.is_empty())
    {
        return Ok(Pattern::Text);
    }
    let mut found = Pattern::Ink(Ink::unknown());
    for drawing in pdf.dict(&own, "XObject")?.unwrap_or_default().values() {
        let is_picture = match pdf.see(drawing)? {
            Obj::Dict(drawing) => pdf.get(&drawing, "Subtype")?.name() == Some("Image"),
            _ => false,
        };
        if !is_picture {
            return Ok(Pattern::Text);
        }
        found = Pattern::Picture;
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(tint: Tint, color: [f64; 3]) -> bool {
        tint.is_exact() && both(tint.low, color, |a, b| (a - b).abs()) < [0.02; 3]
    }

    #[test]
    fn a_colour_is_what_a_person_sees() {
        let lab = Space::Lab {
            white: [0.9642, 1.0, 0.8249],
        };
        assert!(near(lab.tint(&[100.0, 0.0, 0.0]), [1.0; 3]));
        assert!(near(lab.tint(&[0.0, 0.0, 0.0]), [0.0; 3]));
        assert!(near(Space::Cmyk.tint(&[0.0; 4]), [1.0; 3]));
        assert!(near(Space::Cmyk.first(), [0.0; 3]));
        let table = Space::Indexed {
            base: Box::new(Space::Rgb),
            table: vec![255, 0, 0, 255, 255, 255],
        };
        assert!(near(table.first(), [1.0, 0.0, 0.0]));
        assert!(near(table.tint(&[1.0]), [1.0; 3]));
        assert_eq!(table.tint(&[2.0]), Tint::ANY);
        let ink = |function| Space::Inks {
            count: 1,
            base: Box::new(Space::Gray),
            function,
        };
        let dark = ink(Function::Power {
            from: vec![1.0],
            to: vec![0.0],
            power: 1.0,
        });
        assert!(near(dark.first(), [0.0; 3]));
        assert!(near(dark.tint(&[0.0]), [1.0; 3]));
        assert_eq!(ink(Function::Unknown).first(), Tint::ANY);
    }

    #[test]
    fn two_colours_are_alike_when_no_part_differs_much() {
        let gray = |n: f64| Space::Gray.tint(&[n]);
        assert!(gray(1.0).may_equal(gray(0.95)));
        assert!(!gray(1.0).may_equal(gray(0.85)));
        assert!(!gray(0.85).may_equal(gray(1.0)));
        assert!(Tint::ANY.may_equal(gray(0.5)));
        let yellow = |blue: f64| Space::Rgb.tint(&[1.0, 1.0, blue]);
        assert!(yellow(0.9).may_equal(Tint::WHITE));
        assert!(!yellow(0.5).may_equal(Tint::WHITE));
        assert!(Tint::BLACK.over(Tint::WHITE, 0.07).may_equal(Tint::WHITE));
        assert!(gray(0.05).may_equal(Tint::BLACK));
        assert!(!gray(0.2).may_equal(Tint::BLACK));
        assert!(lightness([1.0; 3]) > 99.9 && lightness([0.0; 3]) == 0.0);
    }

    #[test]
    fn functions_side_by_side_are_followed() {
        let part = |from: f64, to: f64| Function::Power {
            from: vec![from],
            to: vec![to],
            power: 1.0,
        };
        let row = Function::Row {
            parts: vec![part(0.0, 0.4), part(0.9, 0.6)],
            ends: vec![0.5, 1.0],
            codes: vec![0.0, 1.0, 0.0, 1.0],
            domain: [0.0, 1.0],
        };
        assert_eq!(row.at(&[0.25]), Some(vec![0.2]));
        assert_eq!(row.at(&[0.5]), Some(vec![0.9]));
        assert_eq!(row.at(&[1.0]), Some(vec![0.6]));
        assert_eq!(row.ends(), Some((vec![0.0], vec![0.9])));
        let samples = Function::Samples {
            rows: vec![vec![0.0], vec![1.0], vec![0.5]],
            domain: [0.0, 1.0],
        };
        assert_eq!(samples.at(&[0.25]), Some(vec![0.5]));
        assert_eq!(samples.at(&[1.0]), Some(vec![0.5]));
        assert_eq!(samples.ends(), Some((vec![0.0], vec![1.0])));
    }
}
