//! From the codes of a font to letters and widths. A code without a known
//! letter stays unknown; it is never replaced.

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use super::file::{Pdf, broken, unsupported};
use super::object::{Dict, Lexer, Obj};
use crate::FileFault;

pub(crate) struct Font {
    wide: bool,
    letters: BTreeMap<u32, String>,
    /// Codes that the encoding and the table of letters read differently.
    unclear: BTreeSet<u32>,
    widths: BTreeMap<u32, f64>,
    other_width: Option<f64>,
    /// The drawings of the letters, for a font of drawings.
    signs: Option<BTreeMap<u32, Rc<Sign>>>,
    /// From the units of those drawings to parts of the font size.
    pub matrix: [f64; 6],
    /// What those drawings name.
    pub resources: Dict,
}

const USUAL: [f64; 6] = [0.001, 0.0, 0.0, 0.001, 0.0, 0.0];

/// A letter that is a drawing.
pub(crate) struct Sign {
    pub drawn: Drawn,
    pub steps: Vec<u8>,
    /// It uses the resources of its font.
    pub is_named: bool,
}

/// What a letter puts on the page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Drawn {
    /// Its shape, in the colour of the text.
    Shape,
    /// A drawing with colours of its own.
    InOwnColors,
    Nothing,
}

pub(crate) struct Glyph {
    pub sign: Option<Rc<Sign>>,
    pub letters: String,
    /// In parts of the font size.
    pub width: f64,
    /// Word spacing applies to it.
    pub is_space_code: bool,
}

/// The letters of the codes 128 to 159 of Windows-1252.
const WIN: &str = "€\0‚ƒ„…†‡ˆ‰Š‹Œ\0Ž\0\0‘’“”•–—˜™š›œ\0žŸ";
/// The letters of the codes 128 to 255 of Mac Roman.
const MAC: &str = "ÄÅÇÉÑÖÜáàâäãåçéèêëíìîïñóòôöõúùûü†°¢£§•¶ß®©™´¨≠ÆØ∞±≤≥¥µ∂∑∏π∫ªºΩæø¿¡¬√ƒ≈∆«»…\u{a0}ÀÃÕŒœ–—“”‘’÷◊ÿŸ⁄€‹›ﬁﬂ‡·‚„‰ÂÊÁËÈÍÎÏÌÓÔ\u{f8ff}ÒÚÛÙıˆ˜¯˘˙˚¸˝˛ˇ";
const NAMES: &str = "\
    space  exclam ! quotedbl \" numbersign # dollar $ percent % ampersand & \
    quotesingle ' parenleft ( parenright ) asterisk * plus + comma , hyphen - \
    period . slash / zero 0 one 1 two 2 three 3 four 4 five 5 six 6 seven 7 \
    eight 8 nine 9 colon : semicolon ; less < equal = greater > question ? at @ \
    bracketleft [ backslash \\ bracketright ] asciicircum ^ underscore _ grave ` \
    braceleft { bar | braceright } asciitilde ~ exclamdown ¡ cent ¢ sterling £ \
    currency ¤ yen ¥ brokenbar ¦ section § dieresis ¨ copyright © ordfeminine ª \
    guillemotleft « logicalnot ¬ registered ® macron ¯ degree ° plusminus ± \
    twosuperior ² threesuperior ³ acute ´ mu µ paragraph ¶ periodcentered · \
    cedilla ¸ onesuperior ¹ ordmasculine º guillemotright » onequarter ¼ \
    onehalf ½ threequarters ¾ questiondown ¿ Agrave À Aacute Á Acircumflex Â \
    Atilde Ã Adieresis Ä Aring Å AE Æ Ccedilla Ç Egrave È Eacute É \
    Ecircumflex Ê Edieresis Ë Igrave Ì Iacute Í Icircumflex Î Idieresis Ï \
    Eth Ð Ntilde Ñ Ograve Ò Oacute Ó Ocircumflex Ô Otilde Õ Odieresis Ö \
    multiply × Oslash Ø Ugrave Ù Uacute Ú Ucircumflex Û Udieresis Ü Yacute Ý \
    Thorn Þ germandbls ß agrave à aacute á acircumflex â atilde ã adieresis ä \
    aring å ae æ ccedilla ç egrave è eacute é ecircumflex ê edieresis ë \
    igrave ì iacute í icircumflex î idieresis ï eth ð ntilde ñ ograve ò \
    oacute ó ocircumflex ô otilde õ odieresis ö divide ÷ oslash ø ugrave ù \
    uacute ú ucircumflex û udieresis ü yacute ý thorn þ ydieresis ÿ \
    Gbreve Ğ gbreve ğ Idotaccent İ Idot İ dotlessi ı Scedilla Ş scedilla ş \
    Euro € quotesinglbase ‚ florin ƒ quotedblbase „ ellipsis … dagger † \
    daggerdbl ‡ circumflex ˆ perthousand ‰ Scaron Š guilsinglleft ‹ OE Œ \
    Zcaron Ž quoteleft ‘ quoteright ’ quotedblleft “ quotedblright ” bullet • \
    endash – emdash — tilde ˜ trademark ™ scaron š guilsinglright › oe œ \
    zcaron ž Ydieresis Ÿ fi ﬁ fl ﬂ minus − nbspace \u{a0} nonbreakingspace \u{a0}";

/// The letter that a glyph name stands for.
fn named(name: &str) -> Option<String> {
    let plain = name.split('.').next().filter(|plain| !plain.is_empty())?;
    if let [letter] = plain.as_bytes()
        && letter.is_ascii_alphabetic()
    {
        return Some(char::from(*letter).to_string());
    }
    if plain == "space" {
        return Some(" ".to_owned());
    }
    let mut words = NAMES.split(' ').filter(|word| !word.is_empty()).skip(1);
    while let (Some(known), Some(letter)) = (words.next(), words.next()) {
        if known == plain {
            return Some(letter.to_owned());
        }
    }
    let hex = plain
        .strip_prefix("uni")
        .filter(|hex| hex.len() == 4)
        .or_else(|| plain.strip_prefix('u').filter(|hex| hex.len() >= 4))?;
    u32::from_str_radix(hex, 16)
        .ok()
        .and_then(char::from_u32)
        .map(String::from)
}

fn base(encoding: &str, code: u8) -> Option<char> {
    let high = |table: &str, from: u8| {
        let at = usize::from(code.checked_sub(from)?);
        table.chars().nth(at).filter(|c| *c != '\0')
    };
    match (encoding, code) {
        ("StandardEncoding", b'\'') => Some('’'),
        ("StandardEncoding", b'`') => Some('‘'),
        (_, 32..=126) => Some(char::from(code)),
        ("WinAnsiEncoding", 128..=159) => high(WIN, 128),
        ("WinAnsiEncoding", 173) => Some('-'),
        ("WinAnsiEncoding", 160..) => Some(char::from(code)),
        ("MacRomanEncoding", 128..) => high(MAC, 128),
        _ => None,
    }
}

const HELVETICA: [u16; 95] = [
    278, 278, 355, 556, 556, 889, 667, 191, 333, 333, 389, 584, 278, 333, 278, 278, 556, 556, 556,
    556, 556, 556, 556, 556, 556, 556, 278, 278, 584, 584, 584, 556, 1015, 667, 667, 722, 722, 667,
    611, 778, 722, 278, 500, 667, 556, 833, 722, 778, 667, 778, 722, 667, 611, 722, 667, 944, 667,
    667, 611, 278, 278, 278, 469, 556, 333, 556, 556, 500, 556, 556, 278, 556, 556, 222, 222, 500,
    222, 833, 556, 556, 556, 556, 333, 500, 278, 556, 500, 722, 500, 500, 500, 334, 260, 334, 584,
];

const MOST_CODES: usize = 200_000;

/// Reads a `ToUnicode` table.
fn table(bytes: &[u8]) -> Option<BTreeMap<u32, String>> {
    let code = |bytes: &[u8]| {
        let mut value = 0_u32;
        for byte in bytes {
            value = value.checked_mul(256)?.checked_add(u32::from(*byte))?;
        }
        Some(value)
    };
    let units = |bytes: &[u8]| -> Vec<u16> {
        let (pairs, _) = bytes.as_chunks::<2>();
        pairs.iter().map(|pair| u16::from_be_bytes(*pair)).collect()
    };
    let mut out = BTreeMap::new();
    let mut lexer = Lexer::new(bytes, 0);
    let mut held: Vec<Obj> = Vec::new();
    let mut left = MOST_CODES;
    while !lexer.at_end() {
        let object = lexer.next()?;
        let Obj::Op(op) = &object else {
            held.push(object);
            continue;
        };
        match op.as_str() {
            "endbfchar" => {
                let (pairs, _) = held.as_chunks::<2>();
                for [from, to] in pairs {
                    let (Obj::Str(from), Obj::Str(to)) = (from, to) else {
                        return None;
                    };
                    out.insert(code(from)?, String::from_utf16(&units(to)).ok()?);
                }
            }
            "endbfrange" => {
                let (triples, _) = held.as_chunks::<3>();
                for [first, last, to] in triples {
                    let (Obj::Str(first), Obj::Str(last)) = (first, last) else {
                        return None;
                    };
                    let (first, last) = (code(first)?, code(last)?);
                    for (step, at) in (first..=last).enumerate() {
                        left = left.checked_sub(1)?;
                        let mut text = match to {
                            Obj::Str(to) => units(to),
                            Obj::Arr(items) => match items.get(step)? {
                                Obj::Str(to) => units(to),
                                _ => return None,
                            },
                            _ => return None,
                        };
                        if matches!(to, Obj::Str(_)) {
                            let end = text.last_mut()?;
                            let Some(next) = end.checked_add(u16::try_from(step).ok()?) else {
                                break;
                            };
                            *end = next;
                        }
                        if let Ok(text) = String::from_utf16(&text) {
                            out.insert(at, text);
                        }
                    }
                }
            }
            _ => {}
        }
        held.clear();
    }
    Some(out)
}

impl Font {
    pub(crate) fn load(pdf: &Pdf<'_>, dict: &Dict) -> Result<Font, FileFault> {
        let to_unicode = match dict.get("ToUnicode") {
            Some(object) => match pdf.stream(object)? {
                Some(stream) => {
                    Some(table(&pdf.unpack(&stream)?).ok_or_else(|| broken("a table of letters"))?)
                }
                None => None,
            },
            None => None,
        };
        match pdf.get(dict, "Subtype")?.name() {
            Some("Type0") => Font::wide(pdf, dict, to_unicode.unwrap_or_default()),
            Some(kind) => Font::simple(pdf, dict, to_unicode, kind),
            None => Err(broken("a font without a kind")),
        }
    }

    fn wide(pdf: &Pdf<'_>, dict: &Dict, letters: BTreeMap<u32, String>) -> Result<Font, FileFault> {
        if pdf.get(dict, "Encoding")?.name() != Some("Identity-H") {
            return Err(unsupported("a font with codes of its own"));
        }
        let fonts = pdf.list(dict, "DescendantFonts")?;
        let Some(Obj::Dict(font)) = fonts.first() else {
            return Err(broken("a font without glyphs"));
        };
        let mut widths = BTreeMap::new();
        let mut items = pdf.list(font, "W")?.into_iter();
        let bad = || broken("the widths of a font");
        let number = |n: Option<Obj>| {
            let n = n
                .and_then(|n| n.count())
                .and_then(|n| u32::try_from(n).ok());
            n.ok_or_else(bad)
        };
        let mut left = MOST_CODES;
        while let Some(first) = items.next() {
            let first = number(Some(first))?;
            match items.next() {
                Some(Obj::Arr(list)) => {
                    for (code, width) in (first..).zip(&list) {
                        widths.insert(code, pdf.see(width)?.num().ok_or_else(bad)?);
                    }
                }
                last => {
                    let last = number(last)?;
                    let width = items.next().and_then(|n| n.num()).ok_or_else(bad)?;
                    for code in first..=last.min(65_535) {
                        left = left.checked_sub(1).ok_or_else(bad)?;
                        widths.insert(code, width);
                    }
                }
            }
        }
        Ok(Font {
            wide: true,
            letters,
            unclear: BTreeSet::new(),
            widths: widths.into_iter().map(|(c, w)| (c, w / 1000.0)).collect(),
            other_width: Some(pdf.get(font, "DW")?.num().unwrap_or(1000.0) / 1000.0),
            signs: None,
            matrix: USUAL,
            resources: Dict::new(),
        })
    }

    fn simple(
        pdf: &Pdf<'_>,
        dict: &Dict,
        to_unicode: Option<BTreeMap<u32, String>>,
        kind: &str,
    ) -> Result<Font, FileFault> {
        let name = pdf.get(dict, "BaseFont")?;
        let name = name.name().unwrap_or_default();
        let descriptor = pdf.dict(dict, "FontDescriptor")?;
        let mut letters = coded(pdf, dict, descriptor.is_none(), kind, name)?;
        let mut unclear = BTreeSet::new();
        for (code, letter) in to_unicode.unwrap_or_default() {
            let named = letters.get(&code);
            if kind != "Type3" && named.is_some_and(|named| !is_same(named, &letter)) {
                unclear.insert(code);
            }
            letters.insert(code, letter);
        }
        let mut matrix = USUAL;
        if kind == "Type3" {
            let own = pdf.list(dict, "FontMatrix")?;
            let own: Vec<f64> = own.iter().filter_map(Obj::num).collect();
            if let [a, b, c, d, e, f] = own.as_slice() {
                matrix = [*a, *b, *c, *d, *e, *f];
            }
            let [a, b, _, d, _, _] = matrix;
            if a <= 0.0 || b != 0.0 || d == 0.0 {
                return Err(unsupported("a font of drawings that are turned"));
            }
        }
        let [scale, ..] = matrix;
        let first = pdf.get(dict, "FirstChar")?.count().unwrap_or(0);
        let first = u32::try_from(first).unwrap_or(0);
        let mut widths: BTreeMap<u32, f64> = BTreeMap::new();
        for (code, width) in (first..).zip(pdf.list(dict, "Widths")?) {
            widths.insert(code, width.num().unwrap_or(0.0) * scale);
        }
        let mut other_width = match &descriptor {
            Some(dict) => pdf.get(dict, "MissingWidth")?.num().map(|w| w * scale),
            None => None,
        };
        if widths.is_empty() {
            match name {
                "Helvetica" | "Arial" | "ArialMT" | "Helvetica-Oblique" => {
                    widths = (32..)
                        .zip(HELVETICA.map(|w| f64::from(w) * scale))
                        .collect();
                }
                name if name.starts_with("Courier") => other_width = Some(0.6),
                _ => {
                    return Err(unsupported(&format!(
                        "the font {name} comes without the widths of its letters"
                    )));
                }
            }
        } else if other_width.is_none() {
            other_width = Some(0.0);
        }
        Ok(Font {
            wide: false,
            letters,
            unclear,
            widths,
            other_width,
            signs: match kind {
                "Type3" => Some(drawings(pdf, dict)?),
                _ => None,
            },
            matrix,
            resources: pdf.dict(dict, "Resources")?.unwrap_or_default(),
        })
    }

    pub(crate) fn glyphs(&self, text: &[u8]) -> Result<Vec<Glyph>, FileFault> {
        let codes: Vec<u32> = if self.wide {
            let (pairs, odd) = text.as_chunks::<2>();
            if !odd.is_empty() {
                return Err(broken("half a letter"));
            }
            pairs
                .iter()
                .map(|pair| u32::from(u16::from_be_bytes(*pair)))
                .collect()
        } else {
            text.iter().map(|byte| u32::from(*byte)).collect()
        };
        codes
            .into_iter()
            .map(|code| {
                let letters = self.letters.get(&code).filter(|text| is_known(text));
                let letters = letters.filter(|_| !self.unclear.contains(&code));
                let letters = letters.ok_or_else(|| FileFault::new("pdf_letters", ""))?;
                let width = self.widths.get(&code).copied().or(self.other_width);
                if width.is_none_or(|width| width > 0.0) && letters.chars().all(is_unseen) {
                    return Err(FileFault::new("pdf_letters", ""));
                }
                Ok(Glyph {
                    sign: self.signs.as_ref().map(|signs| {
                        let sign = signs.get(&code).map(Rc::clone);
                        sign.unwrap_or_else(|| Rc::new(Sign::NOTHING))
                    }),
                    letters: letters
                        .chars()
                        .filter(|letter| !is_unseen(*letter))
                        .map(|letter| if letter == '\u{ad}' { '-' } else { letter })
                        .collect(),
                    width: width.ok_or_else(|| unsupported("a letter comes without its width"))?,
                    is_space_code: !self.wide && code == 32,
                })
            })
            .collect()
    }
}

/// What each letter of a font of drawings does.
fn drawings(pdf: &Pdf<'_>, dict: &Dict) -> Result<BTreeMap<u32, Rc<Sign>>, FileFault> {
    let steps = pdf.dict(dict, "CharProcs")?.unwrap_or_default();
    let encoding = pdf.dict(dict, "Encoding")?.unwrap_or_default();
    let nothing = Rc::new(Sign::NOTHING);
    let mut known: BTreeMap<String, Rc<Sign>> = BTreeMap::new();
    let mut out = BTreeMap::new();
    let mut code = 0_u32;
    for item in pdf.list(&encoding, "Differences")? {
        let Obj::Name(name) = item else {
            code = item
                .count()
                .and_then(|at| u32::try_from(at).ok())
                .unwrap_or(0);
            continue;
        };
        let sign = match (known.get(&name), steps.get(&name)) {
            (Some(sign), _) => Rc::clone(sign),
            (None, Some(steps)) => match pdf.stream(steps)? {
                Some(stream) => Rc::new(drawing(pdf.unpack(&stream)?)),
                None => Rc::clone(&nothing),
            },
            (None, None) => Rc::clone(&nothing),
        };
        known.insert(name, Rc::clone(&sign));
        out.insert(code, sign);
        code = code.saturating_add(1);
    }
    Ok(out)
}

impl Sign {
    const NOTHING: Sign = Sign {
        drawn: Drawn::Nothing,
        steps: Vec::new(),
        is_named: false,
    };
}

fn drawing(steps: Vec<u8>) -> Sign {
    const PAINT: &[&str] = &[
        "S", "s", "f", "F", "f*", "B", "B*", "b", "b*", "sh", "Do", "BI", "Tj", "TJ", "'", "\"",
    ];
    const COLOR: &[&str] = &["g", "rg", "k", "cs", "G", "RG", "K", "CS", "sh", "Do", "BI"];
    const NAMED: &[&str] = &["gs", "Do", "cs", "CS", "scn", "SCN", "sh", "BDC", "Tf"];
    let (mut has_colors, mut is_own, mut is_named) = (false, false, false);
    let mut drawn = Drawn::Nothing;
    let mut lexer = Lexer::new(&steps, 0);
    while let Some(object) = lexer.next() {
        let Obj::Op(op) = &object else {
            continue;
        };
        is_own |= op == "d0";
        has_colors |= COLOR.contains(&op.as_str());
        is_named |= NAMED.contains(&op.as_str());
        if PAINT.contains(&op.as_str()) && drawn != Drawn::InOwnColors {
            drawn = if is_own && has_colors {
                Drawn::InOwnColors
            } else {
                Drawn::Shape
            };
        }
    }
    Sign {
        drawn,
        steps,
        is_named,
    }
}

/// Characters that take no place on a page.
fn is_unseen(letter: char) -> bool {
    matches!(
        letter,
        '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}'
    )
}

/// Whether two texts look the same, though they may be other characters.
fn is_same(a: &str, b: &str) -> bool {
    let plain = |text: &str| {
        let mut out = String::new();
        for letter in text.chars() {
            match letter {
                'ﬁ' => out.push_str("fi"),
                'ﬂ' => out.push_str("fl"),
                '\u{a0}' => out.push(' '),
                '\u{ad}' | '\u{2010}' | '\u{2011}' | '\u{2212}' => out.push('-'),
                '’' => out.push('\''),
                '‘' => out.push('`'),
                '\u{3bc}' => out.push('\u{b5}'),
                '\u{2219}' | '\u{2022}' => out.push('·'),
                'ˉ' => out.push('¯'),
                'Ș' => out.push('Ş'),
                'ș' => out.push('ş'),
                '\u{2126}' => out.push('\u{3a9}'),
                '\u{2206}' => out.push('\u{394}'),
                letter => out.push(letter),
            }
        }
        out
    };
    plain(a) == plain(b)
}

/// Text that says which letters it is: no private and no replaced character.
fn is_known(text: &str) -> bool {
    !text.is_empty()
        && !text.chars().any(|c| {
            matches!(c, '\u{fffd}' | '\u{e000}'..='\u{f8ff}' | '\u{f0000}'..)
                || (c.is_control() && !matches!(c, '\t' | '\n' | '\r'))
        })
}

/// The letters that the encoding of a font of single bytes names.
fn coded(
    pdf: &Pdf<'_>,
    dict: &Dict,
    is_standard: bool,
    kind: &str,
    name: &str,
) -> Result<BTreeMap<u32, String>, FileFault> {
    let encoding = pdf.get(dict, "Encoding")?;
    let is_symbols = name.contains("Symbol") || name.contains("Dingbats");
    let own = if is_standard && !is_symbols && kind != "Type3" {
        "StandardEncoding"
    } else {
        ""
    };
    let start = match &encoding {
        Obj::Name(name) => name.clone(),
        Obj::Dict(dict) => pdf
            .get(dict, "BaseEncoding")?
            .name()
            .unwrap_or(own)
            .to_owned(),
        _ => own.to_owned(),
    };
    let mut out = BTreeMap::new();
    if !start.is_empty() {
        for code in 0..=u8::MAX {
            if let Some(letter) = base(&start, code) {
                out.insert(u32::from(code), letter.to_string());
            }
        }
    }
    if let Obj::Dict(dict) = &encoding {
        let mut code = 0_u32;
        for item in pdf.list(dict, "Differences")? {
            match item {
                Obj::Name(name) => {
                    match named(&name) {
                        Some(letter) => out.insert(code, letter),
                        None => out.remove(&code),
                    };
                    code = code.saturating_add(1);
                }
                other => {
                    let at = other.count().and_then(|at| u32::try_from(at).ok());
                    code = at.ok_or_else(|| broken("the letters of a font"))?;
                }
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn a_letter_is_known_by_its_name_or_its_code() {
        for (name, letter) in [
            ("A", "A"),
            ("space", " "),
            ("Idotaccent", "İ"),
            ("scedilla", "ş"),
            ("exclam", "!"),
            ("nonbreakingspace", "\u{a0}"),
            ("uni011E", "Ğ"),
            ("Acircumflex", "\u{c2}"),
            ("Atilde", "\u{c3}"),
            ("zcaron", "ž"),
            ("a.alt", "a"),
        ] {
            assert_eq!(named(name).as_deref(), Some(letter), "{name}");
        }
        for name in ["g12", "", ".notdef", "!"] {
            assert_eq!(named(name), None, "{name}");
        }
        assert_eq!(WIN.chars().count(), 32);
        assert_eq!(MAC.chars().count(), 128);
        assert_eq!(base("WinAnsiEncoding", 0x80), Some('€'));
        assert_eq!(base("WinAnsiEncoding", 0xe7), Some('ç'));
        assert_eq!(base("WinAnsiEncoding", 0x9f), Some('Ÿ'));
        assert_eq!(base("MacRomanEncoding", 0x8d), Some('ç'));
        assert_eq!(base("MacRomanEncoding", 0xff), Some('ˇ'));
        assert_eq!(base("StandardEncoding", 0xe7), None);
    }

    #[test]
    fn a_table_of_letters_is_read() {
        let table = table(
            b"1 begincodespacerange <0000> <ffff> endcodespacerange\n2 beginbfchar <0003> <0130> <0004> <00660069> endbfchar\n2 beginbfrange <0010> <0012> <0041> <0020> <0021> [<0031> <0032>] endbfrange",
        )
        .unwrap();
        let text: Vec<&str> = table.values().map(String::as_str).collect();
        assert_eq!(text, ["İ", "fi", "A", "B", "C", "1", "2"]);
    }

    #[test]
    fn a_table_of_every_code_has_no_letter_for_half_a_pair() {
        let table = table(b"1 beginbfrange <0000> <ffff> <0000> endbfrange").unwrap();
        assert_eq!(table.get(&0x131).map(String::as_str), Some("ı"));
        assert_eq!(table.get(&0xd800), None);
        assert_eq!(table.len(), 0x1_0000 - 0x800);
    }
}
