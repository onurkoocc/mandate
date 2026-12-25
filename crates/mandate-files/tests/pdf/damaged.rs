//! Damaged files never make the reader panic.

use crate::drawn::{page, stream};
use crate::read;

/// Runs the reader on cut and changed copies of a file.
pub fn damage(file: &[u8], cuts: usize, changes: usize) {
    let mut random = file.len() as u64;
    let mut next = |below: usize| {
        random = random
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (random >> 33) as usize % below
    };
    for _ in 0..cuts {
        let _ = read(&file[..next(file.len())]);
    }
    for _ in 0..changes {
        let mut changed = file.to_vec();
        for _ in 0..=next(4) {
            let place = next(changed.len());
            changed[place] = next(256) as u8;
        }
        let _ = read(&changed);
    }
}

#[test]
fn a_page_with_every_kind_of_step_may_be_damaged() {
    let resources = "/ColorSpace << /S [/Separation /Own /DeviceCMYK << /FunctionType 3 /Domain [0 1] /Bounds [0.5] /Encode [0 1 0 1] \
        /Functions [<< /FunctionType 2 /Domain [0 1] /C0 [0 0 0 0] /C1 [0 1 0 0] /N 1 >> << /FunctionType 2 /Domain [0 1] /C0 [0 1 0 0] /C1 [0 1 0 1] /N 2 >>] >>] \
        /T [/Indexed /DeviceRGB 1 <000000ffffff>] /L [/Lab << /WhitePoint [0.96 1 0.82] >>] >> \
        /ExtGState << /G << /ca 0.5 /CA 0.7 /BM /Multiply /LW 3 /D [[1 2] 0] /SMask /None >> >> \
        /Pattern << /P << /PatternType 2 /Shading << /ShadingType 2 /ColorSpace /DeviceRGB /Extend [true true] /Function << /FunctionType 2 /Domain [0 1] /C0 [0 0 1] /C1 [0 1 0] /N 1 >> >> >> /Q 8 0 R >> \
        /XObject << /X 7 0 R /I 6 0 R >> /Properties << /M << /Type /OCMD /P /AllOn >> >> \
        /Font << /F 4 0 R /T << /Type /Font /Subtype /Type3 /FontMatrix [0.001 0 0 0.001 0 0] /FirstChar 97 /Widths [600] \
        /Encoding << /Differences [97 /a] >> /CharProcs << /a 9 0 R >> /ToUnicode 10 0 R >> >>";
    let form = stream(
        "/Subtype /Form /BBox [0 0 600 800] /Matrix [1 0 0 1 5 5] /Group << /S /Transparency >>",
        "0 g 30 30 100 40 re f 1 g BT /F 9 Tf 40 40 Td (in) Tj ET",
    );
    let tile = stream(
        "/PatternType 1 /PaintType 1 /BBox [0 0 9 9] /Resources << >>",
        "0 0 4 4 re f",
    );
    let letter = stream("", "600 0 0 0 600 700 d1 0 0 500 700 re 1 1 9 9 re f");
    let table = stream("", "1 beginbfchar <61> <0039> endbfchar");
    let steps = "/OC /M BDC EMC BT /T 10 Tf 300 600 Td (a) Tj ET q 0 0 m 600 0 l 600 800 l 0 800 l h W* n /S cs 1 scn 40 690 200 30 re f /T cs 1 sc \
        BT /F 10 Tf 30 TL 50 700 Td (a) Tj 0 g T* [(b) -1600 (c)] TJ ET Q /X Do /G gs 2 w 1 J 0 0 m 9 9 20 20 30 30 c S \
        /Pattern cs /P scn 9 9 9 9 re f /Q scn 30 9 9 9 re b* /L cs 50 1 2 sc 60 9 9 9 re f* \
        q 20 0 0 20 300 300 cm /I Do Q";
    let whole = page(steps, resources, &[&form, &tile, &letter, &table]);
    assert_eq!(read(&whole).0.as_deref(), Ok("a\nb c\n9\nin"));
    damage(&whole, 200, 4_000);
}
