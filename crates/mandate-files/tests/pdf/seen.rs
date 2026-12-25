//! Which text a person sees on a page.

use crate::drawn::{page, stream};
use crate::{read, rule};

const HIDDEN: Result<&str, &str> = Err("pdf_hidden_text");
const UNSURE: Result<&str, &str> = Err("pdf_unsupported");
const SHOWN: Result<&str, &str> = Ok("Pay 100");
const TEXT: &str = "BT /F 10 Tf 50 700 Td (Pay 100) Tj ET";

fn check(steps: &str, resources: &str, objects: &[&str], wanted: Result<&str, &str>) {
    let steps = steps.replace("TEXT", TEXT);
    let found = rule(&page(&steps, resources, objects));
    let found = found.as_deref().map_err(String::as_str);
    assert_eq!(found, wanted, "{steps} | {resources} | {objects:?}");
}

#[test]
fn text_in_the_colour_of_the_page_is_refused() {
    for (steps, wanted) in [
        ("TEXT", SHOWN),
        ("1 g TEXT", HIDDEN),
        ("1 1 1 rg TEXT", HIDDEN),
        ("0 0 0 0 k TEXT", HIDDEN),
        ("0.98 0.97 0.99 rg TEXT", HIDDEN),
        ("/DeviceRGB cs 1 1 1 sc TEXT", HIDDEN),
        ("/DeviceGray cs 1 scn TEXT", HIDDEN),
        ("/DeviceGray cs TEXT", SHOWN),
        ("0.6 g TEXT", SHOWN),
        ("1 1 0 rg TEXT", SHOWN),
        ("q 1 g Q TEXT", SHOWN),
        ("0 g 1 g TEXT", HIDDEN),
        ("1 Tr TEXT", SHOWN),
        ("1 g 1 Tr TEXT", SHOWN),
        ("1 G 1 Tr TEXT", HIDDEN),
        ("1 G 2 Tr TEXT", SHOWN),
        ("1 g 1 G 2 Tr TEXT", HIDDEN),
        ("4 Tr TEXT", UNSURE),
    ] {
        check(steps, "", &[], wanted);
    }
}

#[test]
fn text_is_compared_with_what_was_painted_below_it() {
    for (steps, wanted) in [
        ("0 0 0.5 rg 40 690 200 30 re f 1 g TEXT", SHOWN),
        ("0 0 0.5 rg 40 690 200 30 re f TEXT", HIDDEN),
        ("0 g 40 690 200 30 re f 0.02 g TEXT", HIDDEN),
        ("0 0 0.5 rg 40 500 200 30 re f 1 g TEXT", HIDDEN),
        ("0 g 40 690 200 30 re f 1 g 40 690 200 30 re f TEXT", HIDDEN),
        ("0 g 40 690 200 30 re S 1 g TEXT", HIDDEN),
        ("0 g 40 690 200 30 re n 1 g TEXT", HIDDEN),
        (
            "0 g 40 690 m 240 690 l 240 720 l 40 720 l h f 1 g TEXT",
            SHOWN,
        ),
        ("0 g 40 690 m 240 690 l 40 691 l h f 1 g TEXT", HIDDEN),
        ("0 g 40 690 200 30 re 30 680 220 50 re f* 1 g TEXT", HIDDEN),
        ("0 g 40 690 200 30 re 30 680 220 50 re f 1 g TEXT", SHOWN),
        ("30 w 0 G 40 705 m 240 705 l S 1 g TEXT", SHOWN),
        (
            "30 w 0 G [1 1000] 0 d 40 705 m 240 705 l S 1 g TEXT",
            UNSURE,
        ),
        ("0 g 0 0 m -600 1100 1100 1100 600 0 c f 1 g TEXT", SHOWN),
        ("q 2 0 0 2 0 0 cm 0 g 20 345 100 15 re f Q 1 g TEXT", SHOWN),
        (
            "q 0 0 10 10 re W n 0 g 40 690 200 30 re f Q 1 g TEXT",
            HIDDEN,
        ),
    ] {
        check(steps, "", &[], wanted);
    }
}

#[test]
fn text_that_something_was_painted_over_is_refused() {
    for (steps, wanted) in [
        ("TEXT 40 690 200 30 re f", HIDDEN),
        ("TEXT 1 g 40 690 200 30 re f", HIDDEN),
        ("TEXT 1 g 40 690 20 30 re f", HIDDEN),
        ("TEXT 40 500 200 30 re f", SHOWN),
        ("TEXT 40 690 200 30 re S", SHOWN),
        ("TEXT 0.5 w 40 703 m 240 703 l S", SHOWN),
        ("TEXT 30 w 40 705 m 240 705 l S", HIDDEN),
    ] {
        check(steps, "", &[], wanted);
    }
}

#[test]
fn text_outside_what_is_shown_is_refused() {
    for (steps, wanted) in [
        ("q 0 0 100 100 re W n TEXT Q", HIDDEN),
        ("q 40 690 200 30 re W n TEXT Q", SHOWN),
        ("q 40 690 200 30 re W n 0 0 100 100 re W* n TEXT Q", HIDDEN),
        ("q 0 0 100 100 re W n Q TEXT", SHOWN),
        ("q 0 0 m 1200 0 l 0 1600 l h W n TEXT Q", SHOWN),
        ("q 0 0 m 600 0 l 600 800 l h W n TEXT Q", HIDDEN),
        ("q 40 690 20 30 re W n TEXT Q", HIDDEN),
        ("BT /F 10 Tf 0.5 Tz 50 700 Td (Pay 100) Tj ET", HIDDEN),
    ] {
        check(steps, "", &[], wanted);
    }
}

#[test]
fn transparency_is_followed() {
    let states = "/ExtGState << /None << /ca 0 >> /Faint << /ca 0.04 >> /Half << /ca 0.5 >> \
        /Mark << /BM /Multiply >> /Light << /BM /Screen >> /Mask << /SMask << /S /Alpha >> >> \
        /Font << /Font [4 0 R 9] >> /Lines << /CA 0 >> >>";
    for (steps, wanted) in [
        ("/None gs TEXT", HIDDEN),
        ("/Faint gs TEXT", HIDDEN),
        ("/Half gs TEXT", SHOWN),
        ("/Half gs 1 g TEXT", HIDDEN),
        ("/Lines gs TEXT", SHOWN),
        ("/Lines gs 1 Tr TEXT", HIDDEN),
        ("/None gs 0 g 40 690 200 30 re f /Lines gs 1 g TEXT", HIDDEN),
        ("TEXT q /Mark gs 1 1 0 rg 40 690 200 30 re f Q", SHOWN),
        ("TEXT q /Mark gs 0 g 40 690 200 30 re f Q", HIDDEN),
        ("TEXT q /Half gs 0.5 g 40 690 200 30 re f Q", SHOWN),
        ("TEXT q /Light gs 1 g 40 690 200 30 re f Q", UNSURE),
        ("/Mask gs TEXT", UNSURE),
        ("/Font gs TEXT", UNSURE),
        ("/Absent gs TEXT", SHOWN),
    ] {
        check(steps, states, &[], wanted);
    }
}

#[test]
fn colours_of_every_kind_are_known_or_not_trusted() {
    let light = "<< /FunctionType 2 /Domain [0 1] /C0 [1] /C1 [0] /N 1 >>";
    let program = stream(
        "/FunctionType 4 /Domain [0 1] /Range [0 1]",
        "{ 1 exch sub }",
    );
    let profile = stream("/N 3", "made-up");
    let samples = stream(
        "/FunctionType 0 /Domain [0 1] /Range [0 1] /Size [2] /BitsPerSample 8 /Filter /ASCIIHexDecode",
        "ff00>",
    );
    let fade = |from: &str, to: &str| {
        format!(
            "<< /PatternType 2 /Shading << /ShadingType 2 /ColorSpace /DeviceRGB /Coords [0 0 600 0] /Extend [true true] \
             /Function << /FunctionType 2 /Domain [0 1] /C0 [{from}] /C1 [{to}] /N 1 >> >> >>"
        )
    };
    let tile = stream(
        "/PatternType 1 /PaintType 1 /TilingType 1 /BBox [0 0 9 9] /XStep 9 /YStep 9 /Resources << >>",
        "0 0 4 4 re f",
    );
    let words = stream(
        "/PatternType 1 /PaintType 1 /TilingType 1 /BBox [0 0 9 9] /XStep 9 /YStep 9 /Resources << /Font << /F 4 0 R >> >>",
        "BT /F 5 Tf (Pay 900) Tj ET",
    );
    let spaces = format!(
        "/ColorSpace << /Ink [/Separation /Own /DeviceGray {light}] /Program [/Separation /Own /DeviceGray 7 0 R] \
         /Profile [/ICCBased 8 0 R] /Table [/Indexed /DeviceRGB 1 <000000ffffff>] /Samples [/Separation /Own /DeviceGray 9 0 R] \
         /Lab [/Lab << /WhitePoint [0.96 1 0.82] >>] >> \
         /Pattern << /Dark {} /Light {} /Tile 10 0 R /Words 11 0 R >>",
        fade("0 0 0.6", "0 0.3 0.6"),
        fade("0 0 0.6", "1 1 1"),
    );
    let objects = [program, profile, samples, tile, words];
    let objects: Vec<&str> = objects.iter().map(String::as_str).collect();
    for (steps, wanted) in [
        ("/Ink cs TEXT", SHOWN),
        ("/Ink cs 0 scn TEXT", HIDDEN),
        ("/Samples cs 1 scn TEXT", SHOWN),
        ("/Samples cs 0 scn TEXT", HIDDEN),
        ("/Program cs 1 scn TEXT", UNSURE),
        ("/Profile cs 1 1 1 scn TEXT", HIDDEN),
        ("/Profile cs 0 0 0 scn TEXT", SHOWN),
        ("/Table cs 1 sc TEXT", HIDDEN),
        ("/Table cs 0 sc TEXT", SHOWN),
        ("/Lab cs 100 0 0 sc TEXT", HIDDEN),
        ("/Lab cs 20 0 0 sc TEXT", SHOWN),
        ("/Absent cs 1 sc TEXT", UNSURE),
        ("/Pattern cs /Dark scn TEXT", SHOWN),
        ("/Pattern cs /Light scn TEXT", UNSURE),
        ("/Pattern cs /Tile scn TEXT", UNSURE),
        ("/Pattern cs /Dark scn 40 690 200 30 re f 1 g TEXT", SHOWN),
        ("/Pattern cs /Light scn 40 690 200 30 re f 1 g TEXT", UNSURE),
        ("/Pattern cs /Tile scn 40 690 200 30 re f 1 g TEXT", UNSURE),
        ("/Pattern cs /Tile scn 40 500 200 30 re f 0 g TEXT", SHOWN),
        ("/Pattern cs /Words scn 40 500 200 30 re f 0 g TEXT", UNSURE),
    ] {
        check(steps, &spaces, &objects, wanted);
    }
    let shading = "/Shading << /S << /ShadingType 2 /ColorSpace /DeviceGray /Coords [0 0 1 0] /Extend [true true] \
        /Function << /FunctionType 2 /Domain [0 1] /C0 [0] /C1 [0.3] /N 1 >> >> >>";
    check(
        "q 40 690 200 30 re W n /S sh Q 1 g TEXT",
        shading,
        &[],
        SHOWN,
    );
    check("q 40 690 200 30 re W n /S sh Q TEXT", shading, &[], UNSURE);
    check("TEXT /S sh", shading, &[], HIDDEN);
}

#[test]
fn a_drawing_inside_a_page_keeps_the_colours_around_it() {
    let form = |entries: &str, steps: &str| {
        let steps = steps.replace("TEXT", TEXT);
        stream(
            &format!(
                "/Subtype /Form /BBox [0 0 600 800] /Resources << /Font << /F 4 0 R >> >> {entries}"
            ),
            &steps,
        )
    };
    let own = "/XObject << /X 7 0 R >> /ExtGState << /None << /ca 0 >> /Half << /ca 0.5 >> >>";
    let plain = form("", "TEXT");
    let white = form("", "1 g TEXT");
    let small = form("", "TEXT").replace("/BBox [0 0 600 800]", "/BBox [0 0 600 100]");
    let group = form("/Group << /S /Transparency >>", "TEXT");
    let bar = form("", "0 g 40 690 200 30 re f");
    for (steps, object, wanted) in [
        ("/X Do", &plain, SHOWN),
        ("1 g /X Do", &plain, HIDDEN),
        ("3 Tr /X Do", &plain, HIDDEN),
        ("/None gs /X Do", &plain, HIDDEN),
        ("/None gs /X Do", &group, HIDDEN),
        ("/Half gs /X Do", &group, SHOWN),
        ("/X Do", &white, HIDDEN),
        ("0 g 40 690 200 30 re f /X Do", &white, SHOWN),
        ("/X Do", &small, HIDDEN),
        ("/X Do 1 g TEXT", &bar, SHOWN),
        ("TEXT /X Do", &bar, HIDDEN),
    ] {
        check(steps, own, &[object], wanted);
    }
}

#[test]
fn letters_that_are_drawings_have_to_draw_something() {
    let font = |glyph: &str| {
        let width = "/FirstChar 97 /Widths [600]";
        [
            format!(
                "<< /Type /Font /Subtype /Type3 /FontBBox [0 0 600 700] /FontMatrix [0.001 0 0 0.001 0 0] {width} \
                 /Encoding << /Differences [97 /a] >> /CharProcs << /a 8 0 R >> >>"
            ),
            stream("", glyph),
        ]
    };
    let text = "BT /T 10 Tf 50 700 Td (a) Tj ET";
    for (steps, glyph, wanted) in [
        ("TEXT", "600 0 0 0 600 700 d1 0 0 500 700 re f", Ok("a")),
        ("1 g TEXT", "600 0 0 0 600 700 d1 0 0 500 700 re f", HIDDEN),
        ("TEXT", "600 0 0 0 600 700 d1", HIDDEN),
        ("TEXT", "600 0 0 0 600 700 d1 0 0 500 700 re n", HIDDEN),
        ("TEXT", "600 0 d0 1 g 0 0 500 700 re f", UNSURE),
        ("TEXT", "600 0 d0 0 0 500 700 re f", Ok("a")),
    ] {
        let objects = font(glyph);
        let objects: Vec<&str> = objects.iter().map(String::as_str).collect();
        let bytes = page(
            &steps.replace("TEXT", text),
            "/Font << /T 7 0 R >>",
            &objects,
        );
        let found = rule(&bytes);
        let found = found.as_deref().map_err(String::as_str);
        assert_eq!(found, wanted, "{steps} {glyph}");
    }
}

#[test]
fn a_letter_that_is_drawn_as_a_shape_is_not_left_out() {
    let sign = |x: u32, y: u32, size: u32| {
        let (right, top, middle) = (x + size, y + size, x + size / 2);
        format!("{TEXT} {x} {y} m {right} {y} l {middle} {top} l h f")
    };
    let letters = Err("pdf_letters");
    for (steps, wanted) in [
        (sign(88, 700, 7), letters),
        (sign(43, 700, 7), letters),
        (sign(30, 700, 7), SHOWN),
        (sign(110, 700, 7), SHOWN),
        (sign(88, 680, 7), SHOWN),
        (sign(88, 690, 40), SHOWN),
    ] {
        check(&steps, "", &[], wanted);
    }
}

#[test]
fn text_under_a_picture_and_on_one_is_noted() {
    let own = "/XObject << /I 6 0 R >>";
    let picture = "q 200 0 0 30 40 690 cm /I Do Q";
    let beside = "q 200 0 0 30 40 500 cm /I Do Q";
    let within = "q 200 0 0 30 40 690 cm BI /W 1 /H 1 /BPC 8 /CS /G ID x EI Q";
    for (steps, wanted) in [
        (
            format!("{TEXT} {picture}"),
            "a.pdf › 1 (text under a picture)",
        ),
        (
            format!("{TEXT} {within}"),
            "a.pdf › 1 (text under a picture)",
        ),
        (format!("{picture} {TEXT}"), "a.pdf › 1 (text on a picture)"),
        (
            format!("{picture} 1 g {TEXT}"),
            "a.pdf › 1 (text on a picture)",
        ),
        (
            format!("{picture} {TEXT} {picture}"),
            "a.pdf › 1 (text under a picture)",
        ),
        (format!("{TEXT} {beside}"), "a.pdf › 1"),
    ] {
        let (text, pictures) = read(&page(&steps, own, &[]));
        assert_eq!(text.as_deref(), Ok("Pay 100"), "{steps}");
        assert_eq!(pictures, [wanted], "{steps}");
    }
    let hidden = format!("1 g {TEXT} {picture}");
    check(&hidden, own, &[], HIDDEN);
    let bar = format!("{picture} 0 g 40 690 200 30 re f {TEXT}");
    check(&bar, own, &[], HIDDEN);
}

#[test]
fn a_page_full_of_drawings_is_refused_in_time() {
    let mut steps = String::from("1 g ");
    for at in 0..40_000 {
        steps.push_str(&format!("{} 0 m 600 800 l 0 {} l f ", at % 600, at % 800));
    }
    steps.push_str("0 g ");
    for _ in 0..20_000 {
        steps.push_str("BT /F 10 Tf 50 700 Td (Pay 100) Tj ET ");
    }
    let start = std::time::Instant::now();
    assert_eq!(rule(&page(&steps, "", &[])), Err("too_large".to_owned()));
    assert!(start.elapsed() < std::time::Duration::from_secs(60));
}
