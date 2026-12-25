//! What stands on the screen of a Windows pseudo console. It does not pass on
//! what a program writes: it draws its own screen again, with moves of the
//! cursor in place of empty lines and rows of spaces.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing)]

#[derive(Default)]
pub struct Screen {
    rows: Vec<Vec<char>>,
    row: usize,
    column: usize,
    /// Bytes that are not a whole letter yet.
    rest: Vec<u8>,
    /// A command to the terminal that has begun.
    command: Option<String>,
}

impl Screen {
    /// Takes bytes of the console, and gives what a terminal answers to them.
    pub fn take(&mut self, bytes: &[u8]) -> String {
        self.rest.extend_from_slice(bytes);
        let good = match std::str::from_utf8(&self.rest) {
            Ok(text) => text.len(),
            Err(error) => {
                assert!(error.error_len().is_none(), "the screen is not UTF-8");
                error.valid_up_to()
            }
        };
        let text: Vec<u8> = self.rest.drain(..good).collect();
        let mut answers = String::new();
        for c in String::from_utf8(text).unwrap().chars() {
            self.one(c, &mut answers);
        }
        answers
    }

    fn one(&mut self, c: char, answers: &mut String) {
        if let Some(command) = &mut self.command {
            command.push(c);
            let is_whole = match command.as_bytes()[0] {
                b'[' => command.len() > 1 && ('@'..='~').contains(&c),
                b']' => c == '\u{7}' || command.ends_with("\u{1b}\\"),
                b'(' | b')' => command.len() > 1,
                _ => true,
            };
            if is_whole {
                let command = self.command.take().unwrap();
                if let Some(command) = command.strip_prefix('[') {
                    self.obey(command, answers);
                }
            }
            return;
        }
        match c {
            '\u{1b}' => self.command = Some(String::new()),
            '\r' => self.column = 0,
            '\n' => self.row += 1,
            '\u{8}' => self.column = self.column.saturating_sub(1),
            c if c.is_control() => {}
            c => {
                let column = self.column;
                let row = self.line();
                if row.len() <= column {
                    row.resize(column + 1, ' ');
                }
                row[column] = c;
                self.column += 1;
            }
        }
    }

    fn line(&mut self) -> &mut Vec<char> {
        if self.rows.len() <= self.row {
            self.rows.resize(self.row + 1, Vec::new());
        }
        &mut self.rows[self.row]
    }

    fn obey(&mut self, command: &str, answers: &mut String) {
        let (given, what) = command.split_at(command.len() - 1);
        let numbers: Vec<usize> = given.split(';').map(|n| n.parse().unwrap_or(0)).collect();
        let first = numbers[0];
        let steps = first.max(1);
        let column = self.column;
        match what {
            "H" | "f" => {
                self.row = steps - 1;
                self.column = numbers.get(1).map_or(0, |n| n.saturating_sub(1));
            }
            "A" => self.row = self.row.saturating_sub(steps),
            "B" => self.row += steps,
            "C" => self.column += steps,
            "D" => self.column = column.saturating_sub(steps),
            "G" => self.column = steps - 1,
            "d" => self.row = steps - 1,
            "J" if first == 2 => self.rows.clear(),
            "J" if first == 0 => {
                self.line().truncate(column);
                self.rows.truncate(self.row + 1);
            }
            "K" if first == 0 => self.line().truncate(column),
            "K" if first == 2 => self.line().clear(),
            "K" => self.line().iter_mut().take(column + 1).for_each(blank),
            "X" => {
                let cells = self.line().iter_mut().skip(column);
                cells.take(steps).for_each(blank);
            }
            "n" if first == 6 => {
                answers.push_str(&format!("\u{1b}[{};{}R", self.row + 1, column + 1));
            }
            "c" if given.is_empty() || given == "0" => answers.push_str("\u{1b}[?61c"),
            _ => {}
        }
    }

    /// The row of the cursor.
    pub fn row(&self) -> usize {
        self.row
    }

    /// The text from a row to the cursor.
    pub fn text(&self, from: usize) -> String {
        let mut text = String::new();
        for at in from..=self.row {
            let row = self.rows.get(at).map_or(&[][..], Vec::as_slice);
            let row: String = row.iter().collect();
            if at < self.row {
                text.push_str(row.trim_end());
                text.push('\n');
            } else {
                text.extend(row.chars().chain(std::iter::repeat(' ')).take(self.column));
            }
        }
        text
    }
}

fn blank(cell: &mut char) {
    *cell = ' ';
}
