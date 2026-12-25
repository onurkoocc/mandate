//! A sheet as it stands in a file, before a program gives it types.

use mandate_runtime::Currency;

/// How a number cell is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Shown {
    /// As it is.
    Plain,
    /// With at least so many digits.
    Zeros(usize),
    /// As a date or a time.
    Date,
    /// In any other form.
    Other,
}

/// The currency that a mark names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mark {
    One(Currency),
    Dollar,
}

impl Mark {
    /// The currency that a sign, `TL` or a code stands for.
    pub(crate) fn of(text: &str) -> Option<Mark> {
        let code = match text {
            "TL" | "₺" => "TRY",
            "€" => "EUR",
            "£" => "GBP",
            "$" => return Some(Mark::Dollar),
            code => code,
        };
        Currency::parse(code).ok().map(Mark::One)
    }

    pub(crate) fn fits(self, currency: Currency) -> bool {
        match self {
            Mark::One(one) => one == currency,
            Mark::Dollar => currency.code() == "USD",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Format {
    pub shown: Shown,
    pub mark: Option<Mark>,
}

impl Format {
    pub(crate) const PLAIN: Format = Format {
        shown: Shown::Plain,
        mark: None,
    };

    /// The meaning of a format code of a workbook, by its first section.
    pub(crate) fn of(code: &str) -> Format {
        let mut bare = String::new();
        let mut marks: Vec<String> = Vec::new();
        let mut literal = String::new();
        let mut elapsed = false;
        let mut chars = code.chars();
        while let Some(c) = chars.next() {
            match c {
                ';' => break,
                '"' => literal.extend(chars.by_ref().take_while(|c| *c != '"')),
                '\\' => literal.extend(chars.next()),
                '_' | '*' => {
                    chars.next();
                }
                '[' => {
                    let inside: String = chars.by_ref().take_while(|c| *c != ']').collect();
                    if let Some(mark) = inside.strip_prefix('$') {
                        let mark = mark.split('-').next().unwrap_or_default();
                        marks.push(mark.trim().to_owned());
                    } else {
                        let unit = inside.to_ascii_lowercase();
                        elapsed |=
                            !unit.is_empty() && unit.chars().all(|c| matches!(c, 'h' | 'm' | 's'));
                    }
                }
                '₺' | '€' | '£' | '$' => marks.push(c.to_string()),
                c => bare.push(c.to_ascii_lowercase()),
            }
        }
        marks.extend(literal.split_whitespace().map(str::to_owned));
        let mark = marks.iter().find_map(|mark| Mark::of(mark));
        let bare = bare.trim();
        let time = elapsed || bare.contains(['h', 's']);
        let shown = if bare == "general" || bare == "@" || bare.is_empty() {
            Shown::Plain
        } else if time || bare.contains(['y', 'd', 'm']) {
            Shown::Date
        } else if bare.chars().all(|c| c == '0') && literal.is_empty() {
            Shown::Zeros(bare.len())
        } else {
            Shown::Other
        };
        Format { shown, mark }
    }

    /// A format that every workbook knows by its number.
    pub(crate) fn built_in(id: u32) -> Format {
        let shown = match id {
            0 | 49 => Shown::Plain,
            1 => Shown::Zeros(1),
            14..=22 | 27..=36 | 45..=47 | 50..=58 => Shown::Date,
            _ => Shown::Other,
        };
        Format { shown, mark: None }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Cell {
    Empty,
    Text(String),
    /// The digits as the file has them.
    Number(String, Format),
    Bool(bool),
    /// An ISO date.
    Iso(String),
    Error(String),
    /// A formula without a saved value.
    NoValue,
}

impl Cell {
    pub(crate) fn is_empty(&self) -> bool {
        match self {
            Cell::Empty => true,
            Cell::Text(text) => text.trim().is_empty(),
            _ => false,
        }
    }

    pub(crate) fn shown(&self) -> &str {
        match self {
            Cell::Empty => "",
            Cell::Text(text) | Cell::Number(text, _) | Cell::Iso(text) | Cell::Error(text) => text,
            Cell::Bool(true) => "TRUE",
            Cell::Bool(false) => "FALSE",
            Cell::NoValue => "=",
        }
    }
}

#[derive(Debug, Default)]
pub(crate) struct GridRow {
    /// Counted from 1.
    pub number: usize,
    pub hidden: bool,
    /// By column, counted from 0, in order.
    pub cells: Vec<(usize, Cell)>,
    /// The columns whose value a formula gave.
    pub formulas: Vec<usize>,
    /// How many cells the row has, where the file says so.
    pub width: Option<usize>,
}

impl GridRow {
    pub(crate) fn cell(&self, column: usize) -> &Cell {
        self.cells
            .binary_search_by_key(&column, |(at, _)| *at)
            .ok()
            .and_then(|at| self.cells.get(at))
            .map_or(&Cell::Empty, |(_, cell)| cell)
    }

    pub(crate) fn is_blank(&self) -> bool {
        self.cells.iter().all(|(_, cell)| cell.is_empty())
    }
}

/// First row, first column, last row, last column; rows counted from 1 and
/// columns from 0.
pub(crate) type Area = (usize, usize, usize, usize);

#[derive(Debug, Default)]
pub(crate) struct Grid {
    pub rows: Vec<GridRow>,
    pub hidden: bool,
    pub hidden_columns: Vec<(usize, usize)>,
    pub merged: Vec<Area>,
    /// Days are counted from 1904.
    pub from_1904: bool,
}

/// `A`, `B`, … `AA` for a column counted from 0.
pub(crate) fn column_name(column: usize) -> String {
    let mut letters = Vec::new();
    let mut left = column.saturating_add(1);
    while left > 0 {
        let digit = left.saturating_sub(1) % 26;
        letters.push(char::from(
            b'A'.saturating_add(u8::try_from(digit).unwrap_or(0)),
        ));
        left = left.saturating_sub(1) / 26;
    }
    letters.iter().rev().collect()
}

/// The column and the row of `B12`.
pub(crate) fn place(text: &str) -> Option<(usize, usize)> {
    let end = text.find(|c: char| c.is_ascii_digit())?;
    let (letters, digits) = text.split_at_checked(end)?;
    if letters.is_empty() || letters.len() > 3 || digits.len() > 7 {
        return None;
    }
    let mut column = 0_usize;
    for letter in letters.bytes() {
        let digit = letter.checked_sub(b'A').filter(|digit| *digit < 26)?;
        column = column
            .checked_mul(26)?
            .checked_add(usize::from(digit))?
            .checked_add(1)?;
    }
    let row = digits.parse().ok().filter(|row| *row > 0)?;
    Some((column.checked_sub(1)?, row))
}
