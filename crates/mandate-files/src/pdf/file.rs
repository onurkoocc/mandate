//! Where the objects of a PDF file stand and how its streams are packed.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use super::object::{Dict, Lexer, Obj};
use crate::bytes::find;
use crate::inflate::{Broken, zlib};
use crate::{FileFault, Limits};

#[derive(Clone, Copy)]
enum Place {
    At(usize),
    In(u32, usize),
    Free,
}

/// The numbers and the places of the objects in an object stream.
type Packed = Rc<(Vec<u8>, Vec<(u32, usize)>)>;

pub(crate) struct Pdf<'a> {
    bytes: &'a [u8],
    places: BTreeMap<u32, Place>,
    pub trailer: Dict,
    left: Cell<usize>,
    packed: RefCell<BTreeMap<u32, Packed>>,
}

pub(crate) fn broken(what: &str) -> FileFault {
    FileFault::damaged(format!("the PDF cannot be read: {what}"))
}

pub(crate) fn unsupported(what: &str) -> FileFault {
    FileFault::new("pdf_unsupported", what)
}

/// A dictionary and the packed bytes behind it.
pub(crate) struct Stream<'a> {
    pub dict: Dict,
    data: &'a [u8],
}

impl<'a> Pdf<'a> {
    pub(crate) fn open(bytes: &'a [u8], limits: &Limits) -> Result<Pdf<'a>, FileFault> {
        let start = find(bytes.get(..1024).unwrap_or(bytes), b"%PDF-", 0)
            .ok_or_else(|| broken("it does not start as a PDF"))?;
        let bytes = bytes.get(start..).unwrap_or_default();
        let mut pdf = Pdf {
            bytes,
            places: BTreeMap::new(),
            trailer: Dict::new(),
            left: Cell::new(limits.unpacked),
            packed: RefCell::new(BTreeMap::new()),
        };
        let tail = bytes.len().saturating_sub(2048);
        let mut last = None;
        let mut from = tail;
        while let Some(at) = find(bytes, b"startxref", from) {
            last = Some(at);
            from = at.saturating_add(1);
        }
        let at = last.ok_or_else(|| broken("its end is missing"))?;
        let mut lexer = Lexer::new(bytes, at.saturating_add(9));
        let mut next = lexer.next().and_then(|at| at.count());
        let mut seen = BTreeSet::new();
        while let Some(at) = next {
            if !seen.insert(at) || seen.len() > 1_000 {
                return Err(broken("its tables of objects go in a circle"));
            }
            let trailer = pdf
                .table(at, limits)
                .ok_or_else(|| broken("a table of objects"))??;
            if let Some(hybrid) = trailer.get("XRefStm").and_then(Obj::count) {
                pdf.table(hybrid, limits)
                    .ok_or_else(|| broken("a table of objects"))??;
            }
            next = match trailer.get("Prev") {
                Some(at) => Some(at.count().ok_or_else(|| broken("a table of objects"))?),
                None => None,
            };
            if pdf.trailer.is_empty() {
                pdf.trailer = trailer;
            }
        }
        if pdf.trailer.contains_key("Encrypt") {
            return Err(FileFault::new("pdf_locked", ""));
        }
        Ok(pdf)
    }

    fn put(&mut self, number: u32, place: Place) {
        self.places.entry(number).or_insert(place);
    }

    fn table(&mut self, at: usize, limits: &Limits) -> Option<Result<Dict, FileFault>> {
        let mut lexer = Lexer::new(self.bytes, at);
        if !lexer.next()?.is_op("xref") {
            return self.stream_table(at, limits);
        }
        loop {
            let first = lexer.next()?;
            if first.is_op("trailer") {
                let Obj::Dict(dict) = lexer.next()? else {
                    return None;
                };
                return Some(Ok(dict));
            }
            let first = u32::try_from(first.count()?).ok()?;
            let count = u32::try_from(lexer.next()?.count()?).ok()?;
            for number in first..first.checked_add(count)? {
                let offset = lexer.next()?.count()?;
                lexer.next()?.count()?;
                let kind = lexer.next()?;
                if kind.is_op("n") {
                    self.put(number, Place::At(offset));
                } else if kind.is_op("f") {
                    self.put(number, Place::Free);
                } else {
                    return None;
                }
            }
        }
    }

    fn stream_table(&mut self, at: usize, limits: &Limits) -> Option<Result<Dict, FileFault>> {
        let (_, object, data) = self.object_at(at)?;
        let Obj::Dict(dict) = object else {
            return None;
        };
        if dict.get("Type").and_then(Obj::name) != Some("XRef") {
            return None;
        }
        let stream = Stream { dict, data: data? };
        let rows = match self.unpack(&stream) {
            Ok(rows) => rows,
            Err(fault) => return Some(Err(fault)),
        };
        let dict = stream.dict;
        let numbers = |name: &str| match dict.get(name) {
            Some(Obj::Arr(items)) => items.iter().map(Obj::count).collect::<Option<Vec<_>>>(),
            _ => None,
        };
        let widths = numbers("W")?;
        let [kind, second, third] = widths.as_slice() else {
            return None;
        };
        if widths.iter().any(|width| *width > 8) {
            return None;
        }
        let index = match dict.get("Index") {
            Some(_) => numbers("Index")?,
            None => vec![0, dict.get("Size")?.count()?],
        };
        let mut rows = rows.into_iter();
        let mut field = |width: usize, absent: usize| {
            if width == 0 {
                return Some(absent);
            }
            let mut value = 0_usize;
            for _ in 0..width {
                value = value.checked_mul(256)?.checked_add(rows.next()?.into())?;
            }
            Some(value)
        };
        let (pairs, _) = index.as_chunks::<2>();
        let mut total = 0_usize;
        for [first, count] in pairs {
            total = total.checked_add(*count)?;
            if total > limits.cells {
                return Some(Err(FileFault::too_large("the PDF has too many objects")));
            }
            for number in *first..first.checked_add(*count)? {
                let (kind, second, third) =
                    (field(*kind, 1)?, field(*second, 0)?, field(*third, 0)?);
                let place = match kind {
                    0 => Place::Free,
                    1 => Place::At(second),
                    2 => Place::In(u32::try_from(second).ok()?, third),
                    _ => return None,
                };
                self.put(u32::try_from(number).ok()?, place);
            }
        }
        Some(Ok(dict))
    }

    /// The number of the object at that place, the object, and the bytes of
    /// its stream.
    fn object_at(&self, at: usize) -> Option<(usize, Obj, Option<&'a [u8]>)> {
        let mut lexer = Lexer::new(self.bytes, at);
        let number = lexer.next()?.count()?;
        lexer.next()?.count()?;
        if !lexer.next()?.is_op("obj") {
            return None;
        }
        let object = lexer.next()?;
        let Obj::Dict(dict) = &object else {
            return Some((number, object, None));
        };
        if !lexer.next().is_some_and(|op| op.is_op("stream")) {
            return Some((number, object, None));
        }
        let rest = self.bytes.get(lexer.at..)?;
        let skip = if rest.starts_with(b"\r\n") {
            2
        } else {
            usize::from(rest.starts_with(b"\n"))
        };
        let start = lexer.at.checked_add(skip)?;
        let length = match dict.get("Length")? {
            Obj::Ref(length) if u32::try_from(number) != Ok(*length) => {
                let Place::At(at) = self.places.get(length)? else {
                    return None;
                };
                let mut lexer = Lexer::new(self.bytes, *at);
                lexer.next()?;
                lexer.next()?;
                lexer.next()?;
                lexer.next()?.count()?
            }
            length => length.count()?,
        };
        let end = start.checked_add(length)?;
        let data = self.bytes.get(start..end)?;
        Lexer::new(self.bytes, end)
            .next()
            .filter(|op| op.is_op("endstream"))?;
        Some((number, object, Some(data)))
    }

    fn load(&self, number: u32) -> Result<(Obj, Option<&'a [u8]>), FileFault> {
        let missing = || broken(&format!("object {number}"));
        match self.places.get(&number) {
            None | Some(Place::Free) => Ok((Obj::Null, None)),
            Some(Place::At(at)) => {
                let (found, object, data) = self.object_at(*at).ok_or_else(missing)?;
                if u32::try_from(found) != Ok(number) {
                    return Err(missing());
                }
                Ok((object, data))
            }
            Some(Place::In(stream, index)) => {
                let packed = self.packed(*stream)?;
                let (other, at) = packed.1.get(*index).ok_or_else(missing)?;
                if *other != number {
                    return Err(missing());
                }
                let object = Lexer::new(&packed.0, *at).next().ok_or_else(missing)?;
                Ok((object, None))
            }
        }
    }

    fn packed(&self, number: u32) -> Result<Packed, FileFault> {
        let missing = || broken(&format!("object {number}"));
        if let Some(packed) = self.packed.borrow().get(&number) {
            return Ok(Rc::clone(packed));
        }
        let Some(Place::At(at)) = self.places.get(&number) else {
            return Err(missing());
        };
        let (_, object, data) = self.object_at(*at).ok_or_else(missing)?;
        let (Obj::Dict(dict), Some(data)) = (object, data) else {
            return Err(missing());
        };
        let stream = Stream { dict, data };
        let bytes = self.unpack(&stream)?;
        let count = |name: &str| {
            let value = stream.dict.get(name).and_then(Obj::count);
            value.ok_or_else(missing)
        };
        let (objects, first) = (count("N")?, count("First")?);
        let mut list = Vec::new();
        let mut lexer = Lexer::new(&bytes, 0);
        for _ in 0..objects {
            let mut number = || lexer.next().and_then(|n| n.count()).ok_or_else(missing);
            let (object, at) = (number()?, number()?);
            let object = u32::try_from(object).map_err(|_| missing())?;
            list.push((object, first.saturating_add(at)));
        }
        let packed = Rc::new((bytes, list));
        self.packed.borrow_mut().insert(number, Rc::clone(&packed));
        Ok(packed)
    }

    /// The object itself where `object` only names it.
    pub(crate) fn see(&self, object: &Obj) -> Result<Obj, FileFault> {
        let mut object = object.clone();
        for _ in 0..16 {
            let Obj::Ref(number) = object else {
                return Ok(object);
            };
            object = self.load(number)?.0;
        }
        Err(broken("a name of a name"))
    }

    pub(crate) fn get(&self, dict: &Dict, name: &str) -> Result<Obj, FileFault> {
        dict.get(name)
            .map_or(Ok(Obj::Null), |object| self.see(object))
    }

    pub(crate) fn dict(&self, dict: &Dict, name: &str) -> Result<Option<Dict>, FileFault> {
        match self.get(dict, name)? {
            Obj::Dict(dict) => Ok(Some(dict)),
            Obj::Null => Ok(None),
            _ => Err(broken(name)),
        }
    }

    pub(crate) fn list(&self, dict: &Dict, name: &str) -> Result<Vec<Obj>, FileFault> {
        match self.get(dict, name)? {
            Obj::Arr(items) => items.iter().map(|item| self.see(item)).collect(),
            Obj::Null => Ok(Vec::new()),
            _ => Err(broken(name)),
        }
    }

    pub(crate) fn stream(&self, object: &Obj) -> Result<Option<Stream<'a>>, FileFault> {
        let Obj::Ref(number) = object else {
            return Ok(None);
        };
        Ok(match self.load(*number)? {
            (Obj::Dict(dict), Some(data)) => Some(Stream { dict, data }),
            _ => None,
        })
    }

    /// The bytes of a stream, unpacked.
    pub(crate) fn unpack(&self, stream: &Stream<'_>) -> Result<Vec<u8>, FileFault> {
        let one_or_more = |name: &str| -> Result<Vec<Obj>, FileFault> {
            Ok(match self.get(&stream.dict, name)? {
                Obj::Arr(items) => items
                    .iter()
                    .map(|item| self.see(item))
                    .collect::<Result<_, _>>()?,
                Obj::Null => Vec::new(),
                one => vec![one],
            })
        };
        let filters = one_or_more("Filter")?;
        let settings = one_or_more("DecodeParms")?;
        let mut data = stream.data.to_vec();
        let left = self.left.get().checked_sub(data.len());
        self.left
            .set(left.ok_or_else(|| FileFault::too_large("the PDF unpacks to too much"))?);
        for (at, filter) in filters.iter().enumerate() {
            let setting = match settings.get(at) {
                Some(Obj::Dict(dict)) => dict.clone(),
                _ => Dict::new(),
            };
            data = match filter.name() {
                Some("FlateDecode" | "Fl") => {
                    let out = zlib(&data, self.left.get()).map_err(|fault| match fault {
                        Broken::Damaged => broken("a packed stream"),
                        Broken::TooLarge => FileFault::too_large("the PDF unpacks to too much"),
                    })?;
                    self.left.set(self.left.get().saturating_sub(out.len()));
                    predicted(out, &setting)?
                }
                Some("ASCIIHexDecode" | "AHx") => {
                    let mut text = vec![b'<'];
                    text.extend(data);
                    match Lexer::new(&text, 0).next() {
                        Some(Obj::Str(out)) => out,
                        _ => return Err(broken("a stream of hex digits")),
                    }
                }
                Some("ASCII85Decode" | "A85") => {
                    base85(&data).ok_or_else(|| broken("a stream in base 85"))?
                }
                other => {
                    let name = other.unwrap_or("unknown");
                    return Err(unsupported(&format!("the filter {name}")));
                }
            };
        }
        Ok(data)
    }
}

fn base85(data: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut group: Vec<u32> = Vec::new();
    for byte in data {
        match byte {
            b'~' => break,
            0 | 9 | 10 | 12 | 13 | 32 => {}
            b'z' if group.is_empty() => out.extend([0; 4]),
            b'!'..=b'u' => {
                group.push(u32::from(byte.wrapping_sub(b'!')));
                if group.len() == 5 {
                    out.extend(four(&group)?);
                    group.clear();
                }
            }
            _ => return None,
        }
    }
    let given = group.len();
    if given == 1 {
        return None;
    }
    if given > 1 {
        group.resize(5, 84);
        out.extend(four(&group)?.into_iter().take(given.saturating_sub(1)));
    }
    Some(out)
}

fn four(group: &[u32]) -> Option<[u8; 4]> {
    let mut value = 0_u32;
    for digit in group {
        value = value.checked_mul(85)?.checked_add(*digit)?;
    }
    Some(value.to_be_bytes())
}

/// Undoes the prediction that a row makes from the row above it.
fn predicted(data: Vec<u8>, setting: &Dict) -> Result<Vec<u8>, FileFault> {
    let number = |name: &str, absent: usize| match setting.get(name) {
        Some(value) => value.count().ok_or_else(|| broken(name)),
        None => Ok(absent),
    };
    let kind = number("Predictor", 1)?;
    if kind == 1 {
        return Ok(data);
    }
    if kind < 10 {
        return Err(unsupported("a TIFF predictor"));
    }
    let (colors, bits) = (number("Colors", 1)?, number("BitsPerComponent", 8)?);
    let columns = number("Columns", 1)?;
    if colors.saturating_mul(bits) > 1_024 || columns > 1 << 24 {
        return Err(broken("a predictor"));
    }
    let pixel = colors.saturating_mul(bits).div_ceil(8).max(1);
    let width = colors
        .saturating_mul(bits)
        .saturating_mul(columns)
        .div_ceil(8);
    let mut out: Vec<u8> = Vec::with_capacity(data.len());
    let mut above = vec![0_u8; width];
    for row in data.chunks(width.saturating_add(1)) {
        let Some((kind, row)) = row.split_first() else {
            break;
        };
        let mut line: Vec<u8> = Vec::with_capacity(width);
        for (at, byte) in row.iter().enumerate() {
            let before = |of: &[u8]| {
                let at = at.checked_sub(pixel)?;
                of.get(at).copied()
            };
            let left = before(&line).unwrap_or(0);
            let up = above.get(at).copied().unwrap_or(0);
            let corner = before(&above).unwrap_or(0);
            let guess = match kind {
                0 => 0,
                1 => left,
                2 => up,
                3 => left.midpoint(up),
                4 => paeth(left, up, corner),
                _ => return Err(broken("a predictor")),
            };
            line.push(byte.wrapping_add(guess));
        }
        out.extend(&line);
        line.resize(width, 0);
        above = line;
    }
    Ok(out)
}

fn paeth(left: u8, up: u8, corner: u8) -> u8 {
    let guess = i16::from(left)
        .wrapping_add(i16::from(up))
        .wrapping_sub(i16::from(corner));
    let far = |from: u8| guess.wrapping_sub(i16::from(from)).unsigned_abs();
    if far(left) <= far(up) && far(left) <= far(corner) {
        left
    } else if far(up) <= far(corner) {
        up
    } else {
        corner
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn a_prediction_is_undone() {
        let setting = |columns: f64| {
            Dict::from([
                ("Predictor".to_owned(), Obj::Num(12.0)),
                ("Columns".to_owned(), Obj::Num(columns)),
            ])
        };
        let rows = [
            [0, 1, 2, 3],
            [1, 5, 1, 1],
            [2, 1, 1, 1],
            [3, 10, 0, 0],
            [4, 1, 1, 1],
        ];
        let out = predicted(rows.concat(), &setting(3.0)).unwrap();
        assert_eq!(
            out,
            [1, 2, 3, 5, 6, 7, 6, 7, 8, 13, 10, 9, 14, 11, 11],
            "none, left, up, average and Paeth"
        );
        assert!(predicted(vec![9, 1, 2, 3], &setting(3.0)).is_err());
    }

    #[test]
    fn base_85_is_read() {
        assert_eq!(
            base85(b"87cURD]i,\"Ebo7~>").as_deref(),
            Some(b"Hello World".as_slice())
        );
        assert_eq!(base85(b"z ~>").as_deref(), Some([0; 4].as_slice()));
        assert_eq!(base85(b"v~>"), None);
        assert_eq!(base85(b"uuuuu"), None);
    }
}
