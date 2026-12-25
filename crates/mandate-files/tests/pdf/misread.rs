//! Pages whose text was once read as something that a person does not see.

use crate::drawn::{page, page_with, stream};
use crate::{read, rule};

const TEXT: &str = "BT /F 10 Tf 50 700 Td (Pay 100) Tj ET ";
const SHOWN: Result<&str, &str> = Ok("Pay 100");
const HIDDEN: Result<&str, &str> = Err("pdf_hidden_text");
const LETTERS: Result<&str, &str> = Err("pdf_letters");
const UNSURE: Result<&str, &str> = Err("pdf_unsupported");

fn text(x: f64, y: f64, size: f64, letters: &str) -> String {
    format!("BT /F {size} Tf {x} {y} Td ({letters}) Tj ET ")
}

fn check(name: &str, bytes: &[u8], wanted: Result<&str, &str>) {
    let found = rule(bytes);
    let found = found.as_deref().map_err(String::as_str);
    assert_eq!(found, wanted, "{name}");
}

fn plain(cases: &[(&str, Result<&str, &str>)]) {
    for (steps, wanted) in cases {
        check(steps, &page(steps, "", &[]), *wanted);
    }
}

#[test]
fn small_text_beside_large_text_keeps_its_letters_and_gaps() {
    let mut letters = text(50.0, 700.0, 40.0, "SUM");
    let mut x = 160.0;
    for letter in ["1", ".", "1", "0", "0", ",", "0", "0"] {
        letters.push_str(&text(x, 700.0, 10.0, letter));
        x += if letter == "." || letter == "," {
            2.78
        } else {
            5.56
        };
    }
    let row = [
        text(50.0, 700.0, 20.0, "Toplam"),
        text(130.0, 700.0, 9.0, "Adet 2"),
        text(159.0, 700.0, 9.0, "450,00 TL"),
    ];
    let narrow = "BT /F 10 Tf 30 Tz 50 700 Td (1) Tj (1) Tj (0) Tj ET ";
    let bold = format!("{TEXT} BT /F 10 Tf 50.3 700 Td (Pay 100) Tj ET ");
    plain(&[
        (&letters, Ok("SUM\t1.100,00")),
        (&row.concat(), Ok("Toplam Adet 2 450,00 TL")),
        (narrow, Ok("110")),
        (&bold, SHOWN),
    ]);
}

#[test]
fn a_step_that_moves_back_is_read_in_the_order_of_the_page() {
    plain(&[
        ("BT /F 10 Tf 50 700 Td [(100) 2224 (9)] TJ ET", Ok("9100")),
        ("BT /F 10 Tf 90 700 Td -11.12 Tc (001) Tj ET", Ok("100")),
        ("BT /F 10 Tf 90 700 Td -0.5 Tc (Pay 100) Tj ET", SHOWN),
        ("BT /F 10 Tf 90 700 Td 2 Tc (100) Tj ET", Ok("100")),
        ("BT /F 10 Tf 90 700 Td 30 Tc (12) Tj ET", Ok("1 2")),
    ]);
}

#[test]
fn numbers_that_stand_higher_or_over_each_other_are_refused() {
    let raised = |x: f64, y: f64, letters: &str| {
        text(50.0, 700.0, 10.0, "Pay 1.234") + &text(x, y, 6.0, letters)
    };
    plain(&[
        (&raised(94.0, 703.5, "56"), UNSURE),
        (&raised(93.0, 701.9, "1"), UNSURE),
        (&raised(93.0, 697.0, "1"), UNSURE),
        (&raised(93.0, 703.5, "a"), Ok("a\nPay 1.234")),
        (&raised(120.0, 703.5, "56"), Ok("56\nPay 1.234")),
        (
            &(TEXT.to_owned() + &text(70.0, 700.0, 10.0, "900")),
            LETTERS,
        ),
        (
            "-1 0 0 1 600 0 cm BT /F 10 Tf 500 700 Td (Pay 106) Tj ET",
            UNSURE,
        ),
        (
            "1 0 0 -1 0 800 cm BT /F 10 Tf 1 0 0 -1 50 100 Tm (Pay 100) Tj ET",
            SHOWN,
        ),
    ]);
}

#[test]
fn text_beyond_the_edge_of_the_page_is_refused() {
    let with = |x: f64, y: f64| TEXT.to_owned() + &text(x, y, 10.0, "9");
    plain(&[
        (&with(50.0, 800.6), HIDDEN),
        (&with(600.5, 650.0), HIDDEN),
        (&with(598.0, 650.0), HIDDEN),
        (&with(50.0, -7.0), HIDDEN),
        (&with(590.0, 650.0), Ok("Pay 100\n9")),
    ]);
    let both = text(50.0, 700.0, 10.0, "Pay 900") + &text(50.0, 500.0, 10.0, "Pay 100");
    let size = "/MediaBox [0 0 600 800]";
    for (steps, box_, wanted) in [
        (
            both.as_str(),
            "/MediaBox [0 0 600 600] /CropBox [0 0 600 800]",
            HIDDEN,
        ),
        (
            TEXT,
            "/MediaBox [0 0 600 800] /CropBox [40 600 500 750]",
            SHOWN,
        ),
        (
            TEXT,
            "/MediaBox [0 0 600 800] /CropBox [700 0 900 800]",
            Err("file_damaged"),
        ),
    ] {
        let bytes = page_with(steps, "", &[], &[(size, box_)]);
        check(box_, &bytes, wanted);
    }
}

#[test]
fn a_table_of_letters_may_not_contradict_the_font() {
    let table = |pairs: &str| {
        stream(
            "",
            &format!(
                "1 begincodespacerange <00> <ff> endcodespacerange 1 beginbfchar {pairs} endbfchar"
            ),
        )
    };
    let named = "/Encoding /WinAnsiEncoding /ToUnicode 7 0 R";
    let widths = "556 ".repeat(95);
    let bare = format!(
        "/Encoding << /Differences [32 /space 48 /zero /g1 80 /P 97 /a 121 /y] >> /ToUnicode 7 0 R \
         /FontDescriptor << >> /FirstChar 32 /Widths [{widths}]"
    );
    let wide = format!("{named} /FirstChar 32 /Widths [{}]", "556 ".repeat(224));
    let minus = TEXT.replace("100", "\\255100");
    for (steps, pairs, font, wanted) in [
        (TEXT, "<31> <0031>", named, SHOWN),
        (TEXT, "<31> <0039>", named, LETTERS),
        (TEXT, "<39> <0020>", named, SHOWN),
        (TEXT, "<31> <0020>", named, LETTERS),
        (TEXT, "<31> <200B>", named, LETTERS),
        (TEXT, "<31> <00310039>", named, LETTERS),
        (TEXT, "<20> <00A0>", named, SHOWN),
        (&minus, "<AD> <00AD>", &wide, Ok("Pay -100")),
        (TEXT, "<31> <0031>", &bare, SHOWN),
        (TEXT, "<31> <200B>", &bare, LETTERS),
    ] {
        let change = [("/Encoding /WinAnsiEncoding", font)];
        let bytes = page_with(steps, "", &[&table(pairs)], &change);
        check(&format!("{steps} {pairs} {font}"), &bytes, wanted);
    }
}

fn own_font(name: &str, glyph: &str, matrix: &str) -> [String; 2] {
    [
        format!(
            "<< /Type /Font /Subtype /Type3 /FontBBox [0 0 5000 1000] /FontMatrix [{matrix}] /FirstChar 97 /Widths [5000] \
             /Encoding << /Differences [97 /{name}] >> /CharProcs << /{name} 8 0 R >> /Resources << /Font << /F 4 0 R >> /XObject << /I 6 0 R >> >> >>"
        ),
        stream("", glyph),
    ]
}

#[test]
fn a_letter_that_is_a_drawing_covers_what_is_below_it() {
    let usual = "0.001 0 0 0.001 0 0";
    let bar = "5000 0 0 -300 5000 1000 d1 0 -300 5000 1300 re f";
    let sign = "5000 0 0 0 500 700 d1 0 0 500 700 re f";
    let over = format!("{TEXT} BT /T 10 Tf 45 700 Td (a) Tj ET");
    let beside = format!("{TEXT} BT /T 10 Tf 200 700 Td (a) Tj ET");
    for (steps, name, glyph, matrix, wanted) in [
        (&over, "X", bar, usual, HIDDEN),
        (&over, "space", bar, usual, LETTERS),
        (&over, "space", "5000 0 0 0 0 0 d1", usual, SHOWN),
        (&beside, "X", sign, usual, Ok("Pay 100\tX")),
        (
            &beside,
            "X",
            "5000 0 0 0 0 0 d1 0 0 0 0 re f",
            usual,
            HIDDEN,
        ),
        (
            &beside,
            "X",
            "5000 0 0 0 0 0 d1 1 g 0 0 500 700 re f",
            usual,
            Ok("Pay 100\tX"),
        ),
        (
            &beside,
            "X",
            "5000 0 d0 500 0 0 700 0 0 cm /I Do",
            usual,
            UNSURE,
        ),
        (
            &beside,
            "X",
            "5000 0 d0 BT /F 900 Tf (9) Tj ET",
            usual,
            UNSURE,
        ),
        (&beside, "X", sign, "0.001 0 0 -0.001 0 0", UNSURE),
    ] {
        let objects = own_font(name, glyph, matrix);
        let objects: Vec<&str> = objects.iter().map(String::as_str).collect();
        let bytes = page(steps, "/Font << /F 4 0 R /T 7 0 R >>", &objects);
        check(&format!("{steps} {name} {glyph}"), &bytes, wanted);
    }
    let table = stream("", "1 beginbfchar <41> <2588> endbfchar");
    let block = format!("{TEXT} BT /B 10 Tf 60 700 Td (AAAAAA) Tj ET");
    let font = "/Font << /F 4 0 R /B << /Type /Font /Subtype /TrueType /BaseFont /Own /FontDescriptor << >> \
        /FirstChar 65 /Widths [600] /ToUnicode 7 0 R >> >>";
    check("block", &page(&block, font, &[&table]), HIDDEN);
}

#[test]
fn text_that_is_drawn_as_shapes_is_refused_or_noted() {
    let total = text(50.0, 700.0, 10.0, "Total: ");
    let sign = |x: u32| {
        let (right, tip) = (x + 5, x + 3);
        format!("{x} 700 m {right} 700 l {tip} 707 l h ")
    };
    let row = |from: u32, end: &str| -> String {
        (0..6)
            .map(|at| sign(from + at * 6) + end)
            .collect::<Vec<_>>()
            .concat()
    };
    let minus =
        |shape: &str| text(50.0, 700.0, 10.0, "Pay") + shape + &text(76.0, 700.0, 10.0, "100");
    let point =
        |shape: &str| text(50.0, 700.0, 10.0, "Pay 1") + shape + &text(77.6, 700.0, 10.0, "00");
    plain(&[
        (&(total.clone() + &row(95, "f ")), LETTERS),
        (&(total.clone() + &row(77, "") + "f"), LETTERS),
        (&(total.clone() + &row(77, "") + "S"), LETTERS),
        (
            &(total.clone() + "95 700 3 7 re 101 700 7 7 re 110 700 m 116 700 l 113 707 l h f"),
            LETTERS,
        ),
        (
            &format!("{TEXT} 1 w 89 700 m 91.5 700 l 91.5 707 l 89 705 l S"),
            LETTERS,
        ),
        (&format!("{TEXT} 1 w 89 700 m 89 707 l S"), LETTERS),
        (&format!("{TEXT} 88 700 1 7.2 re f"), LETTERS),
        (&minus("70 702.6 5 0.8 re f "), LETTERS),
        (&minus("0.8 w 70 703 m 75 703 l S "), LETTERS),
        (&point("75.8 700 1 1 re f "), LETTERS),
        (
            &format!("{TEXT} 50 698 37 0.5 re f 48 695 0.5 15 re f 88 695 0.5 15 re f"),
            SHOWN,
        ),
        (
            &format!("{TEXT} 0.5 w 40 695 200 14 re S 40 709 m 240 709 l S 88 695 m 88 709 l S"),
            SHOWN,
        ),
        (
            &format!("{TEXT} 0.5 g 100 700 60 7 re f 165 700 30 7 re f"),
            SHOWN,
        ),
    ]);
    let apart = format!("{TEXT} 1 0 0 1 0 -300 cm {}", row(77, "f "));
    let (found, notes) = read(&page(&apart, "", &[]));
    assert_eq!(found.as_deref(), Ok("Pay 100"));
    assert_eq!(notes, ["a.pdf › 1 (drawings that may be letters)"]);
}

#[test]
fn a_layer_that_its_members_hide_is_refused() {
    let steps = format!(
        "/OC /M BDC {} EMC {TEXT}",
        text(50.0, 650.0, 10.0, "Pay 900")
    );
    let group = "<< /Type /OCG /Name (a) >>";
    let own = "/Type /Catalog";
    let root = "/Type /Catalog /OCProperties << /OCGs [7 0 R] /D << /ON [7 0 R] AS >> >>";
    for (layer, views, object, wanted) in [
        (
            "<< /Type /OCMD /OCGs [7 0 R] /P /AllOff >>",
            "",
            group,
            HIDDEN,
        ),
        (
            "<< /Type /OCMD /OCGs [7 0 R] /P /AnyOff >>",
            "",
            group,
            HIDDEN,
        ),
        (
            "<< /Type /OCMD /OCGs [7 0 R] /VE [/Not 7 0 R] >>",
            "",
            group,
            HIDDEN,
        ),
        (
            "<< /Type /OCMD /OCGs [7 0 R] >>",
            "",
            group,
            Ok("Pay 100\nPay 900"),
        ),
        ("7 0 R", "", group, Ok("Pay 100\nPay 900")),
        (
            "7 0 R",
            "/AS [<< /Event /View /OCGs [7 0 R] /Category [/View] >>]",
            "<< /Type /OCG /Name (a) /Usage << /View << /ViewState /OFF >> >> >>",
            HIDDEN,
        ),
    ] {
        let root = root.replace("AS", views);
        let resources = format!("/Properties << /M {layer} >>");
        let bytes = page_with(&steps, &resources, &[object], &[(own, &root)]);
        check(layer, &bytes, wanted);
    }
    let form = stream(
        "/Subtype /Form /BBox [0 0 600 800] /OC << /Type /OCMD /P /AllOff /OCGs [6 0 R] >>",
        TEXT,
    );
    let bytes = page("/X Do", "/XObject << /X 7 0 R >>", &[&form]);
    check("a drawing", &bytes, HIDDEN);
}

#[test]
fn a_colour_that_is_not_followed_is_not_trusted() {
    let light = "<< /FunctionType 2 /Domain [0 1] /C0 [1] /C1 [0] /N 1 >>";
    let samples = |entries: &str| {
        stream(
            &format!(
                "/FunctionType 0 /Domain [0 1] /Range [0 1] /Size [2] /BitsPerSample 8 {entries} /Filter /ASCIIHexDecode"
            ),
            "ff00>",
        )
    };
    let (turned, usual) = (samples("/Encode [1 0]"), samples("/Encode [0 1]"));
    let shade = |entries: &str| {
        format!(
            "<< /ShadingType 2 /ColorSpace /DeviceGray {entries} /Extend [true true] \
             /Function << /FunctionType 2 /Domain [0 1] /C0 [0] /C1 [0.3] /N 1 >> >>"
        )
    };
    let resources = format!(
        "/ColorSpace << /N [/Separation /None /DeviceGray {light}] /M [/DeviceN [/None] /DeviceGray {light}] \
         /T [/Separation /Own /DeviceGray 7 0 R] /U [/Separation /Own /DeviceGray 8 0 R] >> \
         /Shading << /S {} /P {} /W {} >>",
        shade("/BBox [0 0 100 100] /Coords [0 0 600 0]"),
        shade("/Coords [9 9 9 9]"),
        shade("/Coords [0 0 600 0]"),
    );
    for (steps, wanted) in [
        ("/N cs 1 scn", UNSURE),
        ("/M cs 1 scn", UNSURE),
        ("/T cs 1 scn", UNSURE),
        ("/U cs 1 scn", SHOWN),
        ("/S sh 1 g", UNSURE),
        ("/P sh 1 g", UNSURE),
        ("/W sh 1 g", SHOWN),
    ] {
        let bytes = page(&format!("{steps} {TEXT}"), &resources, &[&turned, &usual]);
        check(steps, &bytes, wanted);
    }
}

#[test]
fn text_that_is_hardly_seen_is_refused() {
    let states = "/ExtGState << /A << /ca 0.07 >> /B << /ca 0.3 >> >>";
    for (steps, wanted) in [
        ("0.935 g", HIDDEN),
        ("1 1 0.93 rg", HIDDEN),
        ("/A gs", HIDDEN),
        ("0 g 0 0 600 800 re f 0.07 g", HIDDEN),
        ("0 g 0 0 600 800 re f 0 0 0.15 rg", HIDDEN),
        ("0.8 g", SHOWN),
        ("/B gs", SHOWN),
        ("0 g 0 0 600 800 re f 0.3 g", SHOWN),
        ("1 0 0 rg 0 0 600 800 re f 0 0.5 0 rg", SHOWN),
    ] {
        check(
            steps,
            &page(&format!("{steps} {TEXT}"), states, &[]),
            wanted,
        );
    }
    let small = |size: f64| TEXT.to_owned() + &text(50.0, 690.0, size, "Pay 900");
    plain(&[
        (&small(1.1), HIDDEN),
        (&small(4.0), Ok("Pay 100\nPay 900")),
        (
            &format!(
                "{} 1 g 75.5 698 2.7 3.4 re f",
                text(50.0, 700.0, 10.0, "Pay 1,50")
            ),
            HIDDEN,
        ),
    ]);
    let large = page_with(
        &small(1.1),
        "",
        &[],
        &[("/Type /Page ", "/Type /Page /UserUnit 10 ")],
    );
    check("a large unit", &large, Ok("Pay 100\nPay 900"));
}

#[test]
fn a_field_that_no_form_lists_is_not_passed_over() {
    let widget = |entries: &str| {
        format!(
            "<< /Type /Annot /Subtype /Widget {entries} /Rect [40 690 240 720] /AP << /N 8 0 R >> >>"
        )
    };
    let shows = |steps: &str| stream("/Subtype /Form /BBox [0 0 200 30]", steps);
    let words = "1 g 0 0 200 30 re f 0 g BT /F 10 Tf 10 10 Td (Pay 900) Tj ET";
    let size = "/Type /Page ";
    for (entries, steps, wanted, noted) in [
        ("/FT /Tx", words, Err("pdf_form"), false),
        ("", words, Err("pdf_form"), false),
        ("/F 2 /FT /Tx", words, SHOWN, false),
        ("/FT /Tx", "/Tx BMC EMC", SHOWN, false),
        ("/FT /Tx", "BT /F 10 Tf ( ) Tj ET", SHOWN, false),
        ("/FT /Sig", words, SHOWN, true),
        ("/FT /Btn", words, SHOWN, true),
    ] {
        let objects = [widget(entries), shows(steps)];
        let objects: Vec<&str> = objects.iter().map(String::as_str).collect();
        let bytes = page_with(
            TEXT,
            "",
            &objects,
            &[(size, "/Type /Page /Annots [7 0 R] ")],
        );
        check(&format!("{entries} {steps}"), &bytes, wanted);
        assert_eq!(crate::remarks(&bytes) > 0, noted, "{entries} {steps}");
    }
}
