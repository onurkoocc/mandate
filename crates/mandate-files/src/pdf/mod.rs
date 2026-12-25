//! The text of a digital PDF. A page that cannot be read in full, a letter
//! without a meaning or text that nobody sees rejects the whole file.

mod file;
mod font;
mod layout;
mod object;
mod page;
mod paint;
mod seen;
mod signs;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::rc::Rc;

use crate::{FileFault, Limits};
use file::{Pdf, broken, unsupported};
use font::Font;
use object::{Dict, Lexer, Obj};
use page::Page;
use seen::{Frame, Pictures, common, is_empty};

/// A page with pictures or drawn letters, and how they meet its text.
pub(crate) struct WithPictures {
    page: usize,
    meet: Pictures,
}

impl fmt::Display for WithPictures {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.page)?;
        let picture = if self.meet.is_over {
            Some("text under a picture")
        } else if self.meet.is_below {
            Some("text on a picture")
        } else {
            None
        };
        let drawn = self.meet.is_drawn.then_some("drawings that may be letters");
        let meet: Vec<&str> = picture.into_iter().chain(drawn).collect();
        if meet.is_empty() {
            return Ok(());
        }
        write!(f, " ({})", meet.join("; "))
    }
}

/// The text of a file, and the pages with something that is no text.
#[derive(Default)]
pub(crate) struct Found {
    pub text: String,
    pub pictures: Vec<WithPictures>,
    pub remarks: Vec<usize>,
}

const INHERITED: [&str; 4] = ["Resources", "MediaBox", "CropBox", "Rotate"];

fn pages(pdf: &Pdf<'_>, root: &Dict, limits: &Limits) -> Result<Vec<Dict>, FileFault> {
    let top = root.get("Pages").ok_or_else(|| broken("no pages"))?;
    let mut open = vec![(top.clone(), Dict::new())];
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    while let Some((node, inherited)) = open.pop() {
        if let Obj::Ref(number) = node
            && !seen.insert(number)
        {
            return Err(broken("its pages go in a circle"));
        }
        let Obj::Dict(mut dict) = pdf.see(&node)? else {
            return Err(broken("a page"));
        };
        for (name, value) in &inherited {
            dict.entry(name.clone()).or_insert_with(|| value.clone());
        }
        if !dict.contains_key("Kids") {
            out.push(dict);
        } else {
            let handed: Dict = INHERITED
                .iter()
                .filter_map(|name| Some(((*name).to_owned(), dict.get(*name)?.clone())))
                .collect();
            let Obj::Arr(kids) = pdf.get(&dict, "Kids")? else {
                return Err(broken("a page"));
            };
            open.extend(kids.into_iter().rev().map(|kid| (kid, handed.clone())));
        }
        if out.len().saturating_add(open.len()) > limits.pages {
            return Err(FileFault::too_large("the PDF has too many pages"));
        }
    }
    Ok(out)
}

fn has_value(pdf: &Pdf<'_>, root: &Dict) -> Result<bool, FileFault> {
    let Some(form) = pdf.dict(root, "AcroForm")? else {
        return Ok(false);
    };
    let mut open: Vec<(Obj, bool)> = pdf
        .list(&form, "Fields")?
        .into_iter()
        .map(|field| (field, false))
        .collect();
    let mut left = 100_000_usize;
    while let Some((field, is_signature)) = open.pop() {
        left = left
            .checked_sub(1)
            .ok_or_else(|| FileFault::too_large("the PDF has too many fields"))?;
        let Obj::Dict(field) = field else {
            continue;
        };
        let is_signature = match pdf.get(&field, "FT")?.name() {
            Some(kind) => kind == "Sig",
            None => is_signature,
        };
        let is_empty = match pdf.get(&field, "V")? {
            Obj::Null => true,
            Obj::Str(text) => text.is_empty(),
            Obj::Name(name) => name == "Off",
            _ => false,
        };
        if !is_signature && !is_empty {
            return Ok(true);
        }
        let kids = pdf.list(&field, "Kids")?;
        open.extend(kids.into_iter().map(|kid| (kid, is_signature)));
    }
    Ok(false)
}

fn hides_layers(pdf: &Pdf<'_>, root: &Dict) -> Result<bool, FileFault> {
    let Some(layers) = pdf.dict(root, "OCProperties")? else {
        return Ok(false);
    };
    let Some(first) = pdf.dict(&layers, "D")? else {
        return Ok(false);
    };
    if pdf.get(&first, "BaseState")?.name() == Some("OFF") || !pdf.list(&first, "OFF")?.is_empty() {
        return Ok(true);
    }
    if pdf.list(&first, "AS")?.is_empty() {
        return Ok(false);
    }
    for layer in pdf.list(&layers, "OCGs")? {
        let Obj::Dict(layer) = layer else {
            continue;
        };
        let usage = pdf.dict(&layer, "Usage")?.unwrap_or_default();
        let view = pdf.dict(&usage, "View")?.unwrap_or_default();
        if pdf.get(&view, "ViewState")?.name() == Some("OFF") {
            return Ok(true);
        }
    }
    Ok(false)
}

/// What is shown of a page.
fn area(pdf: &Pdf<'_>, page: &Dict) -> Result<Frame, FileFault> {
    let mut shown = None;
    for name in ["CropBox", "MediaBox"] {
        let numbers: Vec<f64> = pdf.list(page, name)?.iter().filter_map(Obj::num).collect();
        if let [a, b, c, d] = numbers.as_slice() {
            let frame = [a.min(*c), b.min(*d), a.max(*c), b.max(*d)];
            shown = Some(shown.map_or(frame, |shown| common(shown, frame)));
        }
    }
    shown
        .filter(|shown| !is_empty(*shown))
        .ok_or_else(|| broken("a page without a size"))
}

/// What a field on a page shows, when it is not empty.
enum Field {
    Nothing,
    /// The words of a button or a signature.
    Words,
    Value,
}

fn field(pdf: &Pdf<'_>, widget: &Dict) -> Result<Field, FileFault> {
    let flags = pdf.get(widget, "F")?.count().unwrap_or(0);
    if flags & 0b10_0010 != 0 {
        return Ok(Field::Nothing);
    }
    let looks = pdf.dict(widget, "AP")?.unwrap_or_default();
    let mut look = looks.get("N").cloned().unwrap_or(Obj::Null);
    if pdf.stream(&look)?.is_none()
        && let Obj::Dict(states) = pdf.see(&look)?
    {
        let state = pdf.get(widget, "AS")?;
        let state = state.name().and_then(|name| states.get(name));
        look = state.cloned().unwrap_or(Obj::Null);
    }
    let Some(look) = pdf.stream(&look)? else {
        return Ok(Field::Nothing);
    };
    let steps = pdf.unpack(&look)?;
    let mut lexer = Lexer::new(&steps, 0);
    let mut has_words = false;
    while let Some(object) = lexer.next() {
        has_words |= match object {
            Obj::Str(text) => has_letters(&text),
            Obj::Arr(items) => items
                .iter()
                .any(|item| matches!(item, Obj::Str(text) if has_letters(text))),
            Obj::Op(op) => op == "Do",
            _ => false,
        };
    }
    if !has_words {
        return Ok(Field::Nothing);
    }
    let mut at = widget.clone();
    for _ in 0..16 {
        match pdf.get(&at, "FT")?.name() {
            Some("Sig" | "Btn") => return Ok(Field::Words),
            Some(_) => break,
            None => {}
        }
        match pdf.dict(&at, "Parent")? {
            Some(parent) => at = parent,
            None => break,
        }
    }
    Ok(Field::Value)
}

fn has_letters(text: &[u8]) -> bool {
    text.iter().any(|byte| !matches!(byte, 0 | 32))
}

/// The text of the file.
pub(crate) fn read(bytes: &[u8], limits: &Limits) -> Result<Found, FileFault> {
    let pdf = Pdf::open(bytes, limits)?;
    let root = pdf
        .dict(&pdf.trailer, "Root")?
        .ok_or_else(|| broken("no pages"))?;
    if has_value(&pdf, &root)? {
        return Err(FileFault::new("pdf_form", ""));
    }
    if hides_layers(&pdf, &root)? {
        return Err(FileFault::new("pdf_hidden_text", ""));
    }
    let mut fonts: BTreeMap<u32, Rc<Font>> = BTreeMap::new();
    let mut steps = limits.steps;
    let mut compared = limits.steps.saturating_mul(100);
    let mut found = Found::default();
    let mut texts = Vec::new();
    for (number, dict) in (1_usize..).zip(pages(&pdf, &root, limits)?) {
        let shown = area(&pdf, &dict)?;
        let turn = pdf.get(&dict, "Rotate")?;
        let turn = match turn.num().unwrap_or(0.0).rem_euclid(360.0) {
            0.0 => 0,
            90.0 => 90,
            180.0 => 180,
            270.0 => 270,
            _ => return Err(unsupported("a page turned by an odd angle")),
        };
        let resources = pdf.dict(&dict, "Resources")?.unwrap_or_default();
        let unit = pdf.get(&dict, "UserUnit")?.num().filter(|unit| *unit > 0.0);
        let mut page = Page::new(&pdf, &mut fonts, &mut steps, shown, unit.unwrap_or(1.0));
        page.whole(&content(&pdf, &dict)?, &resources)?;
        let upright = match turn {
            0 => 0,
            90 => 1,
            180 => 2,
            _ => 3,
        };
        let meet = page.judge(upright, &mut compared)?;
        let text = layout::lines(&page.pieces, turn)?;
        if text.is_empty() && (page.pictures > 0 || page.drawings > 0) {
            return Err(FileFault::new("pdf_unread_page", number.to_string()));
        }
        if page.pictures > 0 || meet.is_drawn {
            found.pictures.push(WithPictures { page: number, meet });
        }
        for remark in pdf.list(&dict, "Annots")? {
            let Obj::Dict(remark) = remark else {
                continue;
            };
            let kind = pdf.get(&remark, "Subtype")?;
            let is_noted = match kind.name() {
                Some("Widget") => match field(&pdf, &remark)? {
                    Field::Value => return Err(FileFault::new("pdf_form", "")),
                    Field::Words => true,
                    Field::Nothing => false,
                },
                kind => !matches!(kind, Some("Link" | "Popup")),
            };
            if is_noted && found.remarks.last() != Some(&number) {
                found.remarks.push(number);
            }
        }
        texts.push(text);
    }
    texts.retain(|text| !text.is_empty());
    found.text = texts.join("\n\n");
    Ok(found)
}

fn content(pdf: &Pdf<'_>, page: &Dict) -> Result<Vec<u8>, FileFault> {
    let Some(entry) = page.get("Contents") else {
        return Ok(Vec::new());
    };
    let parts = match pdf.see(entry)? {
        Obj::Arr(parts) => parts,
        _ => vec![entry.clone()],
    };
    let mut out = Vec::new();
    for part in parts {
        let stream = pdf
            .stream(&part)?
            .ok_or_else(|| broken("the content of a page"))?;
        out.extend(pdf.unpack(&stream)?);
        out.push(b'\n');
    }
    Ok(out)
}
