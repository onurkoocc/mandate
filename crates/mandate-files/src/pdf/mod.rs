//! The text of a digital PDF. A page that cannot be read in full, a letter
//! without a meaning or text that nobody sees rejects the whole file.

mod file;
mod font;
mod layout;
mod object;
mod page;
mod paint;
mod seen;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::rc::Rc;

use crate::{FileFault, Limits};
use file::{Pdf, broken, unsupported};
use font::Font;
use object::{Dict, Obj};
use page::Page;
use seen::Pictures;

/// A page with pictures, and how they meet its text.
pub(crate) struct WithPictures {
    page: usize,
    meet: Pictures,
}

impl fmt::Display for WithPictures {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.page)?;
        if self.meet.is_over {
            f.write_str(" (text under a picture)")
        } else if self.meet.is_below {
            f.write_str(" (text on a picture)")
        } else {
            Ok(())
        }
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
    let is_off = pdf.get(&first, "BaseState")?.name() == Some("OFF");
    Ok(is_off || !pdf.list(&first, "OFF")?.is_empty())
}

fn area(pdf: &Pdf<'_>, page: &Dict) -> Result<[f64; 4], FileFault> {
    for name in ["CropBox", "MediaBox"] {
        let numbers: Vec<f64> = pdf.list(page, name)?.iter().filter_map(Obj::num).collect();
        if let [a, b, c, d] = numbers.as_slice() {
            return Ok([a.min(*c), b.min(*d), a.max(*c), b.max(*d)]);
        }
    }
    Err(broken("a page without a size"))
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
        let mut page = Page::new(&pdf, &mut fonts, &mut steps, shown);
        page.whole(&content(&pdf, &dict)?, &resources)?;
        let meet = page.judge(&mut compared)?;
        let text = layout::lines(&page.pieces, turn);
        if text.is_empty() && (page.pictures > 0 || page.drawings > 0) {
            return Err(FileFault::new("pdf_unread_page", number.to_string()));
        }
        if page.pictures > 0 {
            found.pictures.push(WithPictures { page: number, meet });
        }
        for remark in pdf.list(&dict, "Annots")? {
            let Obj::Dict(remark) = remark else {
                continue;
            };
            let kind = pdf.get(&remark, "Subtype")?;
            if !matches!(kind.name(), Some("Link" | "Popup" | "Widget"))
                && found.remarks.last() != Some(&number)
            {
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
