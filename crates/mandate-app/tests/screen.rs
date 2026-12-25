//! The screen of the tests that play a person on Windows, on every system.
#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects
)]

#[path = "common/screen.rs"]
mod screen;

use screen::Screen;

/// What a pseudo console of Windows 11 wrote for a page, a prompt and a card.
const WRITTEN: [&str; 6] = [
    "\u{1b}[?9001h\u{1b}[?1004h",
    "\u{1b}[m\u{1b}]0;C:\\made up\\mandate.exe\u{7}\u{1b}[?25h",
    "\r\n  1   Örnek & Oğlu —    end\r\n-- page 1 of 2: Enter for the next, q to leave -- ",
    "\r\n",
    "\u{1b}[?25l  2   end\u{1b}[6;1HTo approve, type: yes 4321\r\nAnything else decides nothing.\r\n> \u{1b}[?25h",
    "yes 4321\r\n",
];

#[test]
fn a_screen_is_read_as_a_person_sees_it() {
    let mut screen = Screen::default();
    assert_eq!(screen.take(b"\x1b[6n"), "\u{1b}[1;1R");
    assert_eq!(screen.take(b"\x1b[c"), "\u{1b}[?61c");
    for written in &WRITTEN[..3] {
        for byte in written.as_bytes() {
            assert_eq!(screen.take(&[*byte]), "");
        }
    }
    assert!(screen.text(0).ends_with("q to leave -- "));
    let from = screen.row() + 1;
    assert_eq!(screen.text(from), "");
    screen.take(WRITTEN[3].as_bytes());
    screen.take(WRITTEN[4].as_bytes());
    assert_eq!(
        screen.text(from),
        "  2   end\n\nTo approve, type: yes 4321\nAnything else decides nothing.\n> "
    );
    screen.take(WRITTEN[5].as_bytes());
    let all = screen.text(0);
    assert!(
        all.starts_with("\n  1   Örnek & Oğlu —    end\n-- page 1"),
        "{all}"
    );
    assert!(all.ends_with("\n> yes 4321\n"), "{all}");
}

#[test]
fn what_the_console_draws_again_replaces_what_stood_there() {
    let mut screen = Screen::default();
    screen.take(b"one two three\r\nnext\x1b[A\x1b[5G\x1b[3X\x1b[8C\x1b[4DTHREE\x1b[K\r\n");
    assert_eq!(screen.text(0), "one     THREE\n");
    screen.take(b"\x1b[2J\x1b[Hnew\x1b[1;2H\x1b[J");
    assert_eq!(screen.text(0), "n");
}
