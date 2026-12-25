use crate::ir::At;
use crate::node::Result;
use crate::refusal::shown;
use crate::{Refusal, characters};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Token<'a> {
    Word(&'a str),
    Number(&'a str),
    Sign(&'a str),
    /// A text literal without an expression.
    Text,
    /// The start of a text with expressions, its parts and its end.
    TemplateStart,
    Piece,
    Hole,
    HoleEnd,
    TemplateEnd,
    End,
}

#[derive(Debug)]
pub(crate) struct Spot<'a> {
    pub at: At,
    pub token: Token<'a>,
    /// What a text or a piece says once its escapes are read.
    pub text: String,
}

const SIGNS: [&str; 26] = [
    "...", "=>", "->", "==", "!=", "<=", ">=", "-", "+", "*", "<", ">", "=", "(", ")", "{", "}",
    "[", "]", ",", ".", ":", "@", "/", "%", "&",
];

pub(crate) fn at(offset: usize) -> At {
    At(u32::try_from(offset).unwrap_or(u32::MAX))
}

pub(crate) fn syntax(at: At, message: impl Into<String>) -> Refusal {
    Refusal::new("syntax", at, message)
}

struct Lexer<'a> {
    source: &'a str,
    rest: &'a str,
    out: Vec<Spot<'a>>,
    /// For each text being read, how many `{` stand open in its expression.
    open: Vec<usize>,
    comments: Vec<&'a str>,
}

/// The tokens of a program text, the last of them [`Token::End`].
pub(crate) fn lex(source: &str) -> Result<Vec<Spot<'_>>> {
    read(source).map(|lexer| lexer.out)
}

/// The comments of a program text, in order, without their `//`. A signature
/// does not cover them (LOCK-75).
///
/// # Errors
///
/// `syntax` or `escape` for a text that has no tokens.
pub fn comments(source: &str) -> Result<Vec<&str>> {
    read(source).map(|lexer| lexer.comments)
}

fn read(source: &str) -> Result<Lexer<'_>> {
    let mut lexer = Lexer {
        source,
        rest: source,
        out: Vec::new(),
        open: Vec::new(),
        comments: Vec::new(),
    };
    while lexer.step()? {}
    Ok(lexer)
}

/// The text after white space and comments.
pub(crate) fn skip_space(mut rest: &str) -> &str {
    loop {
        rest = rest.trim_start_matches([' ', '\t', '\r', '\n']);
        match rest.strip_prefix("//") {
            Some(comment) => rest = comment.find('\n').map_or("", |i| after(comment, i)),
            None => return rest,
        }
    }
}

fn after(text: &str, offset: usize) -> &str {
    text.get(offset..).unwrap_or_default()
}

impl<'a> Lexer<'a> {
    fn at(&self) -> At {
        at(self.source.len().saturating_sub(self.rest.len()))
    }

    fn push(&mut self, at: At, token: Token<'a>, text: String) {
        self.out.push(Spot { at, token, text });
    }

    fn take(&mut self, length: usize) -> &'a str {
        let (taken, rest) = self
            .rest
            .split_at_checked(length)
            .unwrap_or((self.rest, ""));
        self.rest = rest;
        taken
    }

    fn step(&mut self) -> Result<bool> {
        let before = self.rest;
        self.rest = skip_space(before);
        let skipped = before.len().saturating_sub(self.rest.len());
        if !self.open.is_empty() && before.get(..skipped).is_some_and(|s| s.contains('\n')) {
            return Err(self.open_text());
        }
        let skipped = before.get(..skipped).unwrap_or_default().lines();
        let comments = skipped.filter_map(|line| line.trim_start().strip_prefix("//"));
        self.comments.extend(comments.map(str::trim));
        let at = self.at();
        let Some(first) = self.rest.chars().next() else {
            if !self.open.is_empty() {
                return Err(self.open_text());
            }
            self.push(at, Token::End, String::new());
            return Ok(false);
        };
        if first == '"' {
            self.take(1);
            self.text(at, true)?;
        } else if first.is_ascii_digit() {
            let length = number_length(self.rest);
            let number = self.take(length);
            self.push(at, Token::Number(number), String::new());
        } else if first.is_ascii_alphabetic() || first == '_' {
            let length = word_length(self.rest);
            let word = self.take(length);
            self.push(at, Token::Word(word), String::new());
        } else {
            self.sign(at, first)?;
        }
        Ok(true)
    }

    fn sign(&mut self, at: At, first: char) -> Result<()> {
        let Some(sign) = SIGNS.iter().find(|s| self.rest.starts_with(**s)) else {
            return Err(self.unknown_sign(at, first));
        };
        match (*sign, self.open.last_mut()) {
            ("/", _) if self.rest.starts_with("/*") => {
                return Err(syntax(
                    at,
                    "A comment starts with `//` and ends with its line; there is no `/* */`.",
                )
                .naming("/*"));
            }
            ("/", _) => {
                return Err(syntax(
                    at,
                    "There is no `/`; use ratio(a, b, digits, mode) or portion(m, a, b, mode), or div(a, b) for `Int`.",
                )
                .naming("/"));
            }
            ("%", _) => {
                return Err(syntax(
                    at,
                    "There is no `%`; use mod(a, b), or portion(m, 20, 100, half_up) for a share.",
                )
                .naming("%"));
            }
            ("&", _) => {
                return Err(syntax(at, "There is no `&`; write `and`.").naming("&"));
            }
            ("{", Some(open)) => *open = open.saturating_add(1),
            ("}", Some(0)) => {
                self.take(1);
                self.open.pop();
                self.push(at, Token::HoleEnd, String::new());
                return self.text(at, false);
            }
            ("}", Some(open)) => *open = open.saturating_sub(1),
            _ => {}
        }
        let sign = self.take(sign.len());
        self.push(at, Token::Sign(sign), String::new());
        Ok(())
    }

    fn unknown_sign(&self, at: At, first: char) -> Refusal {
        let (sign, message) = match first {
            '|' if self.rest.starts_with("||") => ("||", "There is no `||`; write `or`."),
            '|' => (
                "|",
                "There is no `|`; write a function value as `r => …`, and `or` between two conditions.",
            ),
            '!' => ("!", "There is no `!`; write `not` before the condition."),
            '\'' | '`' | '“' | '”' | '‘' | '’' => {
                let message = format!("Write a text between double quotes `\"`, not `{first}`.");
                return syntax(at, message).naming(first);
            }
            '?' => ("?", "There is no `?`; write `if a { b } else { c }`."),
            '#' => ("#", "A comment starts with `//`, not with `#`."),
            ';' => (";", "There is no `;`; end a step with a new line."),
            _ => {
                let first = first.to_string();
                let message = format!(
                    "The language has no sign `{}`; write names in ASCII letters, and everything else in a text.",
                    shown(&first)
                );
                return syntax(at, message).naming(first);
            }
        };
        syntax(at, message).naming(sign)
    }

    fn open_text(&self) -> Refusal {
        syntax(
            self.at(),
            "Close the text; a text and the expressions in it stand on one line.",
        )
    }

    /// Reads a text up to its end or to the next expression in it.
    fn text(&mut self, start: At, first: bool) -> Result<()> {
        let mut text = String::new();
        let piece = self.at();
        loop {
            let here = self.at();
            let Some(c) = self.rest.chars().next() else {
                return Err(self.open_text());
            };
            match c {
                '\n' | '\r' => return Err(self.open_text()),
                '"' => {
                    self.take(1);
                    if first {
                        self.push(start, Token::Text, text);
                    } else {
                        if !text.is_empty() {
                            self.push(piece, Token::Piece, text);
                        }
                        self.push(here, Token::TemplateEnd, String::new());
                    }
                    return Ok(());
                }
                '{' => {
                    self.take(1);
                    if first {
                        self.push(start, Token::TemplateStart, String::new());
                    }
                    if !text.is_empty() {
                        self.push(piece, Token::Piece, text);
                    }
                    self.push(here, Token::Hole, String::new());
                    self.open.push(0);
                    return Ok(());
                }
                '\\' => {
                    let escape = self.rest.chars().nth(1);
                    text.push(match escape {
                        Some(c @ ('"' | '\\' | '{')) => c,
                        Some('n') => '\n',
                        _ => {
                            let written: String = self.rest.chars().take(2).collect();
                            return Err(Refusal::new(
                                "escape",
                                here,
                                format!("There is no escape `{}`; a text knows \\\", \\\\, \\{{ and \\n.", shown(&written)),
                            )
                            .naming(written));
                        }
                    });
                    self.take(2);
                }
                c => {
                    self.take(c.len_utf8());
                    text.push(c);
                }
            }
        }
    }
}

fn word_length(text: &str) -> usize {
    text.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .unwrap_or(text.len())
}

/// Digits, more digits after points, then letters: `1.0.2`, `0.20`, `20m`.
fn number_length(text: &str) -> usize {
    let digits = |from: usize| {
        let rest = after(text, from);
        from.saturating_add(
            rest.find(|c: char| !c.is_ascii_digit())
                .unwrap_or(rest.len()),
        )
    };
    let mut end = digits(0);
    while after(text, end).starts_with('.') {
        let next = digits(end.saturating_add(1));
        if next == end.saturating_add(1) {
            break;
        }
        end = next;
    }
    end.saturating_add(word_length(after(text, end)))
}

/// Refuses a character of IR-5. A carriage return is a line end only before
/// a line feed.
pub(crate) fn check_characters(source: &str) -> Result<()> {
    let mut from = 0;
    while let Some((offset, c)) = characters::refused(after(source, from)) {
        let offset = from.saturating_add(offset);
        if c != '\r' || !after(source, offset).starts_with("\r\n") {
            return Err(characters::text_control(c, at(offset)));
        }
        from = offset.saturating_add(1);
    }
    Ok(())
}
