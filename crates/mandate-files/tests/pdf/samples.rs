//! Files of other producers. `README.md` says where each comes from.

use crate::damaged::damage;
use crate::read;

const HEAD: &str = "FATURA Fatura No: ORN2026000000017 Satıcı: Uydurma Kırtasiye Ltd. Şti.";
const ROWS: &str = "Çizgili defter 450,00 TL İğne, ağ ve şömiz 784,56 TL";
const SUM: &str = "Genel Toplam: 1.234,56 TL";

enum Wanted {
    /// The whole text, and what is noted about its picture.
    All(&'static str),
    /// Another page with this whole text.
    Other(&'static str),
    /// The file does not hold the last line at all.
    NoSum,
    Refused(&'static str),
}
use Wanted::{All, NoSum, Other, Refused};

const SAMPLES: &[(&str, Wanted)] = &[
    ("cairo-plain", All("")),
    ("chromium-baseline", Other("Toplam Adet 2 450,00 TL")),
    ("chromium-clear", NoSum),
    ("chromium-covered", All("under")),
    ("chromium-cut", NoSum),
    ("chromium-gradient", All("")),
    ("chromium-outlines", Refused("pdf_letters")),
    ("chromium-plain", All("")),
    ("chromium-white", Refused("pdf_hidden_text")),
    ("cups-text", Refused("pdf_letters")),
    ("dompdf-plain", All("")),
    ("dompdf-white", Refused("pdf_hidden_text")),
    ("firefox-covered", All("under")),
    ("firefox-plain", All("")),
    ("firefox-white", Refused("pdf_hidden_text")),
    ("fop-plain", All("")),
    ("fpdf2-plain", All("")),
    ("ghostscript-again", All("")),
    ("groff-plain", Refused("pdf_letters")),
    ("jspdf-plain", All("")),
    ("libreoffice-calc", All("")),
    ("libreoffice-white", Refused("pdf_hidden_text")),
    ("libreoffice-writer", All("")),
    ("lualatex-plain", All("")),
    ("matplotlib-plain", Refused("pdf_letters")),
    ("mutool-clean", All("")),
    ("pdf-lib-times", Refused("pdf_unsupported")),
    ("pdfkit-plain", All("")),
    ("pdftex-plain", All("")),
    ("qpdf-linear", All("")),
    ("qpdf-locked", Refused("pdf_locked")),
    ("reportlab-bar", All("")),
    ("reportlab-dark", Refused("pdf_hidden_text")),
    ("reportlab-form", Refused("pdf_form")),
    ("reportlab-letterhead", All("on")),
    ("reportlab-scan", All("under")),
    ("reportlab-unseen", Refused("pdf_hidden_text")),
    ("tcpdf-bare", All("")),
    ("tcpdf-plain", Refused("pdf_hidden_text")),
    ("typst-plain", All("")),
    ("weasyprint-covered", All("under")),
    ("weasyprint-plain", All("")),
    ("weasyprint-white", Refused("pdf_hidden_text")),
    ("wkhtmltopdf-covered", All("under")),
    ("wkhtmltopdf-plain", All("")),
    ("wkhtmltopdf-white", Refused("pdf_hidden_text")),
    ("xelatex-plain", All("")),
];

fn folder() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/pdf/samples")
}

#[test]
fn every_sample_is_read_as_it_looks_or_refused_by_name() {
    let mut wrong = Vec::new();
    for (name, wanted) in SAMPLES {
        let bytes = std::fs::read(folder().join(format!("{name}.pdf"))).expect(name);
        let (text, pictures) = read(&bytes);
        let text = text.map(|text| {
            let words: Vec<&str> = text.split_whitespace().collect();
            let text = words.join(" ").replace(" Açıklama Tutar ", " ");
            let text = text.trim_start_matches("table ");
            text.trim_end_matches(" Page 1").to_owned()
        });
        let (wanted, noted) = match wanted {
            All("") => (Ok(format!("{HEAD} {ROWS} {SUM}")), vec![]),
            All(how) => (
                Ok(format!("{HEAD} {ROWS} {SUM}")),
                vec![format!("a.pdf › 1 (text {how} a picture)")],
            ),
            Other(text) => (Ok((*text).to_owned()), vec![]),
            NoSum => (Ok(format!("{HEAD} {ROWS}")), vec![]),
            Refused(rule) => (Err((*rule).to_owned()), vec![]),
        };
        if text != wanted || pictures != noted {
            wrong.push(format!("{name}: {text:?} {pictures:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    let files = std::fs::read_dir(folder()).unwrap().count();
    assert_eq!(files, SAMPLES.len(), "every sample has its line here");
}

#[test]
fn no_damaged_sample_makes_the_reader_panic() {
    for (name, _) in SAMPLES {
        let bytes = std::fs::read(folder().join(format!("{name}.pdf"))).expect(name);
        damage(&bytes, 5, 40);
    }
}

/// Reads the PDF files of the folder `MANDATE_PDF_FOLDER`, writes the text of
/// each beside it, and fails when one is refused.
#[test]
#[ignore = "needs a folder of files that are not in the repository"]
fn every_pdf_of_a_folder_is_read() {
    let folder = std::env::var("MANDATE_PDF_FOLDER").unwrap();
    let mut refused = Vec::new();
    let mut count = 0;
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|end| end != "pdf") {
            continue;
        }
        count += 1;
        match read(&std::fs::read(&path).unwrap()) {
            (Ok(text), _) => std::fs::write(path.with_extension("txt"), text).unwrap(),
            (Err(rule), _) => refused.push(format!("{}: {rule}", path.display())),
        }
    }
    println!("{count} files, {} refused", refused.len());
    assert!(count > 0 && refused.is_empty(), "{}", refused.join("\n"));
}
