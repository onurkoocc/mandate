//! The readers and writers on made-up files.

#![allow(
    clippy::panic,
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects
)]

use mandate_files::{
    About, CellKind, Column, FileFault, FolderFile, Language, Limits, NoteKind, Others, Read,
    Reason, Sheet, check_csv, check_workbook, columns_of_rejected, read_csv, read_efatura,
    read_sheet, read_text_folder, write_csv, write_workbook,
};
use mandate_runtime::{Currency, Date, Dec, Int, Money, Month, Record, Value};

fn column(field: &str, label: &str, kind: CellKind) -> Column {
    Column {
        field: field.to_owned(),
        label: label.to_owned(),
        others: Others::default(),
        kind,
        optional: false,
    }
}

fn with_others(column: Column, label: &[&str], currency: &[&str]) -> Column {
    let owned = |names: &[&str]| names.iter().map(|&name| name.to_owned()).collect();
    Column {
        others: Others {
            label: owned(label),
            currency: owned(currency),
        },
        ..column
    }
}

fn optional(field: &str, label: &str, kind: CellKind) -> Column {
    Column {
        optional: true,
        ..column(field, label, kind)
    }
}

fn currency(code: &str) -> Currency {
    Currency::parse(code).unwrap()
}

fn lira() -> CellKind {
    CellKind::Money(currency("TRY"))
}

fn csv(text: &str, columns: &[Column]) -> Result<Read, FileFault> {
    read_csv(
        text.as_bytes(),
        "list",
        "a.csv",
        columns,
        &Limits::default(),
    )
}

/// The rows as canonical text without origins, and the reasons.
fn seen(read: &Read) -> Vec<String> {
    read.lines()
        .iter()
        .map(|line| match &line.row {
            Ok(fields) => Value::Record(fields.clone()).to_canonical(),
            Err(reasons) => reasons
                .iter()
                .map(|reason| format!("{} {}", reason.rule(), reason.column().unwrap_or("")))
                .collect::<Vec<_>>()
                .join(", "),
        })
        .collect()
}

fn notes(read: &Read) -> Vec<(NoteKind, usize, String)> {
    read.notes()
        .iter()
        .map(|note| (note.kind, note.count, note.places.join(" ")))
        .collect()
}

fn payments() -> Vec<Column> {
    vec![
        column("no", "Fatura No", CellKind::Text),
        column("amount", "Tutar", lira()),
        optional("day", "Vade", CellKind::Date),
    ]
}

#[test]
fn a_csv_file_gives_every_row_or_a_reason() {
    let text = "Ödeme listesi;;\r\n\r\nFatura No;Tutar;Vade\r\n A-1 ;1.250,50;31.12.2026\r\n;5;\r\nA-2;1,234;\r\n;;\r\nA-3;x;32.1.2026\r\nA-4;1\r\nA-5;1;;fazla\r\nFatura No;Tutar;Vade\r\n\"A;\"\"6\";-7 TL;1.7.2026";
    let read = csv(text, &payments()).unwrap();
    assert_eq!(
        seen(&read),
        [
            r#"{"amount":{"$currency":"TRY","$money":"1250.5"},"day":{"$some":{"$date":"2026-12-31"}},"no":"A-1"}"#,
            "empty Fatura No",
            "amount_finer Tutar",
            "number_form Tutar, date_form Vade",
            "too_few_cells ",
            "too_many_cells ",
            "header_again ",
            r#"{"amount":{"$currency":"TRY","$money":"-7"},"day":{"$some":{"$date":"2026-07-01"}},"no":"A;\"6"}"#,
        ]
    );
    assert_eq!(notes(&read), [(NoteKind::AboveHeader, 1, "1".to_owned())]);
    let first = &read.rows()[0];
    let origin = &first.sources().unwrap().origins()[0];
    assert_eq!(
        (origin.input(), origin.name(), origin.part(), origin.row()),
        ("list", "a.csv", None, Int::new(4))
    );
    let rejected = read.rejected(Language::Tr);
    assert_eq!(rejected.len() + read.rows().len(), read.lines().len());
    assert_eq!(
        rejected[2].field("reason").unwrap(),
        Value::Text("Tutar: sayı değil (x); Vade: tarih değil (32.1.2026)".to_owned())
    );
    assert_eq!(
        rejected[2].field("raw").unwrap(),
        Value::Text("A-3 | x | 32.1.2026".to_owned())
    );
}

#[test]
fn the_row_of_the_column_names_chooses_the_separator() {
    let two = [
        column("a", "A", CellKind::Text),
        column("b", "B", CellKind::Dec),
    ];
    let one = [column("b", "B", CellKind::Dec)];
    for text in [
        "A;B\nx;1,5",
        "A,B\nx,\"1,5\"",
        "A\tB\nx\t1,5",
        "sep=;\nA;B\nx;1,5",
        "\u{feff}A;B\rx;1,5\r",
    ] {
        let read = csv(text, &two).unwrap();
        assert_eq!(seen(&read), [r#"{"a":"x","b":{"$dec":"1.5"}}"#], "{text:?}");
    }
    assert_eq!(
        seen(&csv("B\n1,5\n2", &one).unwrap()),
        [r#"{"b":{"$dec":"1.5"}}"#, r#"{"b":{"$dec":"2"}}"#]
    );
    let read = csv("A,B\nx,1,5", &two).unwrap();
    assert_eq!(seen(&read), ["too_many_cells "]);
    let wide: Vec<u8> = [0xff, 0xfe]
        .into_iter()
        .chain("A\tB\nİ\t1".encode_utf16().flat_map(u16::to_le_bytes))
        .collect();
    let read = read_csv(&wide, "list", "a.csv", &two, &Limits::default()).unwrap();
    assert_eq!(seen(&read), [r#"{"a":"İ","b":{"$dec":"1"}}"#]);
}

#[test]
fn a_csv_file_that_cannot_be_read_as_a_whole_stops() {
    let columns = payments();
    let rule = |text: &str| csv(text, &columns).unwrap_err().rule();
    assert_eq!(rule(""), "column_missing");
    assert_eq!(rule("Fatura No;Tutar\nA;1"), "column_missing");
    assert_eq!(rule("Fatura No;Tutar;Vade;Tutar\nA;1;;2"), "column_twice");
    assert_eq!(rule("Fatura No;Tutar;Vade\n\"A;1;\nB;2;"), "file_damaged");
    assert_eq!(rule("Fatura No;Tutar;Vade\n\"A\"x;1;"), "file_damaged");
    assert_eq!(rule("Fatura No;Tutar;Vade\nA\0;1;"), "text_nul");
    let turkish = b"Fatura No;Tutar;Vade\n\xde;1;";
    let fault = read_csv(turkish, "list", "a.csv", &columns, &Limits::default()).unwrap_err();
    assert_eq!(fault.rule(), "not_utf8");
    let small = Limits {
        rows: 2,
        ..Limits::default()
    };
    let fault = read_csv(
        b"Fatura No;Tutar;Vade\nA;1;\nB;1;",
        "list",
        "a.csv",
        &columns,
        &small,
    );
    assert_eq!(fault.unwrap_err().rule(), "too_large");
    assert!(
        csv("Fatura No\nA", &columns)
            .unwrap_err()
            .detail()
            .ends_with("missing: \"Tutar\", \"Vade\"")
    );
}

#[test]
fn a_point_for_fractions_makes_one_group_unclear() {
    let columns = [column("kg", "Kg", CellKind::Dec)];
    assert_eq!(
        seen(&csv("Kg\n1.234\n2.500", &columns).unwrap()),
        [r#"{"kg":{"$dec":"1234"}}"#, r#"{"kg":{"$dec":"2500"}}"#]
    );
    assert_eq!(
        seen(&csv("Kg\n1.234\n2.50", &columns).unwrap()),
        ["number_unclear Kg", r#"{"kg":{"$dec":"2.5"}}"#]
    );
}

#[test]
fn a_column_is_found_by_any_of_its_names_and_by_no_other() {
    let any = CellKind::AnyMoney(Some("Döviz".to_owned()));
    let columns = [
        with_others(
            column("no", "Fatura No", CellKind::Text),
            &["Belge No", "Fatura Numarası"],
            &[],
        ),
        with_others(column("amount", "Tutar", any), &["Net"], &["Birim"]),
    ];
    let first = csv("Fatura No;Tutar;Döviz\nA-1;5;USD\n", &columns).unwrap();
    for text in [
        "Belge No;Net;Birim\nA-1;5;USD\n",
        "Birim;Fatura Numarası;Tutar\nUSD;A-1;5\n",
        "Belge  No;Net;Döviz;Not\nA-1;5;USD;x\n",
    ] {
        assert_eq!(seen(&csv(text, &columns).unwrap()), seen(&first), "{text}");
    }
    for (text, rule, named) in [
        (
            "Fatura No;Belge No;Tutar;Döviz\nA-1;A-2;5;USD\n",
            "column_twice",
            "Belge No",
        ),
        (
            "Fatura No;Tutar;Döviz;Birim\nA-1;5;USD;TRY\n",
            "column_twice",
            "Birim",
        ),
        (
            "Belge No;Belge No;Tutar;Döviz\nA-1;A-2;5;USD\n",
            "column_twice",
            "Belge No",
        ),
        (
            "Fatura;Tutar;Döviz\nA-1;5;USD\n",
            "column_missing",
            "Fatura Numarası",
        ),
        (
            "belge no;Tutar;Döviz\nA-1;5;USD\n",
            "column_missing",
            "Belge No",
        ),
        (
            "Belge No;Tutar;Para\nA-1;5;USD\n",
            "column_missing",
            "Birim",
        ),
    ] {
        let fault = csv(text, &columns).unwrap_err();
        assert_eq!(fault.rule(), rule, "{text}");
        assert!(fault.detail().contains(named), "{}", fault.detail());
    }
    let read = csv("Belge No;Net;Birim\nBelge No;Net;Birim\n;x;USD\n", &columns).unwrap();
    assert_eq!(
        seen(&read),
        ["header_again ", "empty Fatura No, number_form Tutar"]
    );
    let read = csv(
        "Belge No;Net;Birim\nA-1;5;USD\nFatura No;Tutar;Döviz\nA-2;5;USD\nBelge No;Net;x\n",
        &columns,
    );
    let rows = seen(&read.unwrap());
    assert_eq!(rows.len(), 4);
    assert_eq!(rows[1], "header_again ");
    assert_eq!(rows[3], "number_form Tutar");
    let row = Record::new([
        ("no".to_owned(), Value::Text("A-1".to_owned())),
        (
            "amount".to_owned(),
            Value::Money(Money::parse("5", "USD").unwrap()),
        ),
    ]);
    let written = write_csv(&columns, &[Value::Record(row.unwrap())], Language::Tr).unwrap();
    let written = String::from_utf8(written).unwrap();
    assert!(written.contains("Fatura No;Tutar;Döviz\r\n"), "{written}");
}

#[test]
fn one_column_never_fills_two_fields() {
    let columns = [
        with_others(column("no", "No", CellKind::Text), &["Fee "], &[]),
        column("fee", "Fee", CellKind::Text),
    ];
    let fault = csv("Fee;X\nA-1;5\n", &columns).unwrap_err();
    assert_eq!(fault.rule(), "column_twice");
    assert!(fault.detail().contains("\"Fee\""), "{}", fault.detail());
    let blank = [with_others(column("no", "No", CellKind::Text), &[" "], &[])];
    let fault = csv("X;\nA-1;5\n", &blank).unwrap_err();
    assert_eq!(fault.rule(), "column_missing");
}

#[test]
fn a_limit_of_the_program_moves_a_row_to_the_rejected() {
    let mut read = csv("Fatura No;Tutar;Vade\nA;1;\nB;-1;", &payments()).unwrap();
    read.refuse(|row| -> Result<_, ()> {
        let Some(Value::Money(amount)) = row.get("amount") else {
            return Err(());
        };
        let bad = amount.amount().is_negative();
        Ok(bad.then(|| Reason::new("where", Some("Tutar"), &amount.amount().to_string())))
    })
    .unwrap();
    assert_eq!(read.rows().len(), 1);
    assert_eq!(
        read.rejected(Language::En)[0].field("reason").unwrap(),
        Value::Text("Tutar: outside the limit of the program (-1)".to_owned())
    );
}

fn crc(bytes: &[u8]) -> u32 {
    let mut crc = u32::MAX;
    for byte in bytes {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xedb8_8320 * (crc & 1));
        }
    }
    !crc
}

fn zip(parts: &[(&str, &str)]) -> Vec<u8> {
    let (mut out, mut list) = (Vec::new(), Vec::new());
    for (name, body) in parts {
        let mut head = vec![20, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        for n in [crc(body.as_bytes()), body.len() as u32, body.len() as u32] {
            head.extend(n.to_le_bytes());
        }
        head.extend((name.len() as u32).to_le_bytes());
        list.extend(b"PK\x01\x02\x14\0");
        list.extend(&head);
        list.extend([0; 10]);
        list.extend((out.len() as u32).to_le_bytes());
        list.extend(name.as_bytes());
        out.extend(b"PK\x03\x04");
        out.extend(&head);
        out.extend(name.as_bytes());
        out.extend(body.as_bytes());
    }
    let (start, count) = (out.len() as u32, parts.len() as u16);
    out.extend(&list);
    out.extend(b"PK\x05\x06\0\0\0\0");
    out.extend(count.to_le_bytes());
    out.extend(count.to_le_bytes());
    out.extend((list.len() as u32).to_le_bytes());
    out.extend(start.to_le_bytes());
    out.extend([0, 0]);
    out
}

const RELS: &str = r#"<Relationships><Relationship Id="r1" Type="x/officeDocument" Target="xl/workbook.xml"/></Relationships>"#;
const BOOK: &str = r#"<workbook xmlns:r="r"><workbookPr/><sheets><sheet name="Liste" sheetId="1" r:id="r1"/><sheet name="Gizli" sheetId="2" state="hidden" r:id="r1"/></sheets></workbook>"#;
const LINKS: &str = r#"<Relationships><Relationship Id="r1" Type="x/worksheet" Target="/xl/s.xml"/><Relationship Id="r2" Type="x/sharedStrings" Target="t.xml"/><Relationship Id="r3" Type="x/styles" Target="./y.xml"/></Relationships>"#;
const TEXTS: &str = r#"<sst><si><t>No</t></si><si><r><t>Tu</t></r><r><t>tar</t></r><rPh sb="0" eb="1"><t>x</t></rPh></si><si><t xml:space="preserve">Vade </t></si><si><t>A_x000A_1 &amp; ş</t></si></sst>"#;
const STYLES: &str = r##"<styleSheet><numFmts><numFmt numFmtId="164" formatCode="dd\.mm\.yyyy"/><numFmt numFmtId="165" formatCode="#,##0.00\ [$€-407]"/><numFmt numFmtId="166" formatCode="0000"/></numFmts><cellStyleXfs><xf numFmtId="14"/></cellStyleXfs><cellXfs><xf numFmtId="0"/><xf numFmtId="164"/><xf numFmtId="4"/><xf numFmtId="165"/><xf numFmtId="166"/></cellXfs></styleSheet>"##;

fn workbook(sheet: &str) -> Vec<u8> {
    zip(&[
        ("_rels/.rels", RELS),
        ("xl/workbook.xml", BOOK),
        ("xl/_rels/workbook.xml.rels", LINKS),
        ("xl/s.xml", sheet),
        ("xl/t.xml", TEXTS),
        ("xl/y.xml", STYLES),
    ])
}

fn sheet_rows(rows: &str) -> String {
    format!(
        r#"<worksheet><sheetData><row r="1"><c r="A1" t="s"><v>0</v></c><c r="B1" t="s"><v>1</v></c><c r="C1" t="s"><v>2</v></c></row>{rows}</sheetData></worksheet>"#
    )
}

fn workbook_columns() -> Vec<Column> {
    vec![
        column("no", "No", CellKind::Text),
        column("amount", "Tutar", lira()),
        optional("day", "Vade", CellKind::Date),
    ]
}

fn read_book(bytes: &[u8], sheet: &str) -> Result<Read, FileFault> {
    read_sheet(
        bytes,
        "list",
        "a.xlsx",
        Some(sheet),
        &workbook_columns(),
        &Limits::default(),
    )
}

#[test]
fn a_cell_of_a_workbook_is_read_by_what_it_holds() {
    let rows = r#"
        <row r="2"><c r="A2" t="s"><v>3</v></c><c r="B2" s="2"><v>1234.5599999999999</v></c><c r="C2" s="1"><v>46204</v></c></row>
        <row r="3" hidden="1"><c r="A3" s="4"><v>7</v></c><c r="B3" t="str"><f>x</f><v>1.250,5</v></c></row>
        <row r="4"><c r="A4" s="2"><v>7</v></c><c r="B4" s="3"><v>1</v></c><c r="C4"><v>46204</v></c></row>
        <row r="6"><c r="A6"><v>9999493271</v></c><c r="B6"><f>1/0</f></c><c r="C6" s="1"><v>46204.25</v></c></row>
        <row r="7"><c r="A7" s="1"><v>46204</v></c><c r="B7" t="e"><v>#REF!</v></c><c r="C7" t="d"><v>2026-07-01T00:00:00</v></c></row>
        <row r="8"><c r="A8" t="b"><v>1</v></c><c r="B8"><v>0.005</v></c></row>
        <row r="9"><c r="A9" s="2"/></row>"#;
    let sheet = sheet_rows(rows).replace(
        "<sheetData>",
        r#"<cols><col min="3" max="4" hidden="1"/></cols><sheetData>"#,
    );
    let sheet = sheet.replace(
        "</sheetData>",
        r#"</sheetData><mergeCells><mergeCell ref="A1:C1"/><mergeCell ref="A3:A4"/></mergeCells>"#,
    );
    let read = read_book(&workbook(&sheet), "Liste").unwrap();
    assert_eq!(
        seen(&read),
        [
            r#"{"amount":{"$currency":"TRY","$money":"1234.56"},"day":{"$some":{"$date":"2026-07-01"}},"no":"A\n1 & ş"}"#,
            r#"{"amount":{"$currency":"TRY","$money":"1250.5"},"day":null,"no":"0007"}"#,
            "number_display No, currency_differs Tutar, is_a_number Vade",
            "no_saved_value Tutar, date_has_time Vade",
            "is_a_date No, cell_error Tutar",
            "is_yes_or_no No, amount_finer Tutar",
        ]
    );
    assert_eq!(
        notes(&read),
        [
            (NoteKind::HiddenColumn, 1, "C".to_owned()),
            (NoteKind::MergedCells, 1, "A3:A4".to_owned()),
            (NoteKind::Formula, 2, "B3 B6".to_owned()),
            (NoteKind::HiddenRow, 1, "3".to_owned()),
        ]
    );
    let about: Vec<&About> = read.notes().iter().map(|note| &note.about).collect();
    assert_eq!(
        about[..4],
        [
            &About::All,
            &About::Rows(vec![(3, 4)]),
            &About::Rows(vec![(3, 3), (6, 6)]),
            &About::Rows(vec![(3, 3)]),
        ]
    );
    let origin = read.lines()[3].sources.origins()[0].clone();
    assert_eq!((origin.part(), origin.row()), (Some("Liste"), Int::new(6)));
    let hidden = read_book(&workbook(&sheet), "Gizli").unwrap();
    assert!(
        hidden
            .notes()
            .iter()
            .any(|note| note.kind == NoteKind::HiddenSheet)
    );
}

#[test]
fn no_digit_of_an_amount_is_dropped_in_silence() {
    let numbers = [
        "12345678901234.56",
        "99999999999999.96",
        "999999999999999.5",
    ];
    let rows: String = (2..)
        .zip(numbers)
        .map(|(n, digits)| {
            format!(
                r#"<row r="{n}"><c r="A{n}"><v>{digits}</v></c><c r="B{n}"><v>{digits}</v></c></row>"#
            )
        })
        .collect();
    let read = read_book(&workbook(&sheet_rows(&rows)), "Liste").unwrap();
    assert_eq!(
        seen(&read),
        ["number_too_long No, number_too_long Tutar"; 3]
    );
}

#[test]
fn an_amount_in_a_currency_that_is_not_known_is_rejected() {
    let marked = [column("a", "Tutar", CellKind::AnyMoney(None))];
    for code in [
        "#,##0.00 [$¥-411]",
        "#,##0.00 [$₽-419]",
        "[$US$-409]#,##0.00",
        "#,##0.00 &quot;EURO&quot;",
        "#,##0.00 &quot;kr&quot;",
    ] {
        let styles = STYLES.replace(r"#,##0.00\ [$€-407]", code);
        assert!(styles.contains(code));
        let sheet = sheet_rows(
            r#"<row r="2"><c r="A2"><v>1</v></c><c r="B2" s="3"><v>1250.5</v></c></row>"#,
        );
        let book = zip(&[
            ("_rels/.rels", RELS),
            ("xl/workbook.xml", BOOK),
            ("xl/_rels/workbook.xml.rels", LINKS),
            ("xl/s.xml", &sheet),
            ("xl/t.xml", TEXTS),
            ("xl/y.xml", &styles),
        ]);
        let read = read_book(&book, "Liste").unwrap();
        assert_eq!(seen(&read), ["currency_differs Tutar"], "{code}");
        let limits = Limits::default();
        let read = read_sheet(&book, "list", "a", Some("Liste"), &marked, &limits).unwrap();
        assert_eq!(seen(&read), ["currency_unknown Tutar"], "{code}");
    }
}

#[test]
fn every_list_of_a_file_is_counted() {
    let small = Limits {
        cells: 50,
        ..Limits::default()
    };
    let wide = format!("Fatura No;Tutar;Vade{}", ";".repeat(60));
    let fault = read_csv(wide.as_bytes(), "list", "a", &payments(), &small).unwrap_err();
    assert_eq!((fault.rule(), fault.detail()), ("too_large", "row 1"));

    let texts = TEXTS.replace("</sst>", &format!("{}</sst>", "<si/>".repeat(60)));
    let styles = STYLES.replace("</cellXfs>", &format!("{}</cellXfs>", "<xf/>".repeat(60)));
    let merged = format!(
        "</sheetData><mergeCells>{}</mergeCells>",
        r#"<mergeCell ref="A1:B1"/>"#.repeat(60)
    );
    let hidden = format!(
        "<cols>{}</cols><sheetData>",
        r#"<col min="9" max="9" hidden="1"/>"#.repeat(60)
    );
    let sheet = sheet_rows("");
    let read = |sheet: &str, texts: &str, styles: &str| {
        let book = zip(&[
            ("_rels/.rels", RELS),
            ("xl/workbook.xml", BOOK),
            ("xl/_rels/workbook.xml.rels", LINKS),
            ("xl/s.xml", sheet),
            ("xl/t.xml", texts),
            ("xl/y.xml", styles),
        ]);
        read_sheet(
            &book,
            "list",
            "a",
            Some("Liste"),
            &workbook_columns(),
            &small,
        )
        .map_err(|fault| fault.detail().to_owned())
    };
    assert!(read(&sheet, TEXTS, STYLES).is_ok());
    for (found, what) in [
        (read(&sheet, &texts, STYLES), "51 texts"),
        (read(&sheet, TEXTS, &styles), "51 styles"),
        (
            read(&sheet.replace("</sheetData>", &merged), TEXTS, STYLES),
            "51 merged areas",
        ),
        (
            read(&sheet.replace("<sheetData>", &hidden), TEXTS, STYLES),
            "51 columns",
        ),
    ] {
        assert_eq!(found.unwrap_err(), what);
    }
}

#[test]
fn a_sheet_without_a_name_is_the_only_sheet_of_the_workbook() {
    let rows = sheet_rows(r#"<row r="2"><c r="A2" t="s"><v>3</v></c><c r="B2"><v>5</v></c></row>"#);
    let one_sheet = |kept: &str| {
        let start = BOOK.find("<sheet name").unwrap();
        let end = BOOK.find("</sheets>").unwrap();
        let book = format!("{}{kept}{}", &BOOK[..start], &BOOK[end..]);
        zip(&[
            ("_rels/.rels", RELS),
            ("xl/workbook.xml", &book),
            ("xl/_rels/workbook.xml.rels", LINKS),
            ("xl/s.xml", &rows),
            ("xl/t.xml", TEXTS),
            ("xl/y.xml", STYLES),
        ])
    };
    let read = |book: &[u8]| {
        let limits = Limits::default();
        read_sheet(book, "list", "a.xlsx", None, &workbook_columns(), &limits)
    };
    let shown = r#"<sheet name="Liste" r:id="r1"/>"#;
    let hidden = r#"<sheet name="Gizli" state="veryHidden" r:id="r1"/>"#;
    let chart = r#"<sheet name="Grafik" r:id="r9"/>"#;
    for (kept, name) in [(shown, "Liste"), (hidden, "Gizli")] {
        let read = read(&one_sheet(kept)).unwrap();
        assert_eq!(read.part(), Some(name));
        let origin = read.lines()[0].sources.origins().first().unwrap().clone();
        assert_eq!(origin.part(), Some(name));
        let noted = notes(&read).iter().any(|n| n.0 == NoteKind::HiddenSheet);
        assert_eq!(noted, name == "Gizli");
    }
    for (kept, rule) in [
        (format!("{shown}{hidden}"), "sheet_unclear"),
        (format!("{shown}{chart}"), "sheet_unclear"),
        (chart.to_owned(), "sheet_missing"),
        (String::new(), "file_damaged"),
    ] {
        assert_eq!(read(&one_sheet(&kept)).unwrap_err().rule(), rule, "{kept}");
    }
}

#[test]
fn a_workbook_that_cannot_be_read_as_a_whole_stops() {
    let rule = |bytes: &[u8], sheet: &str| read_book(bytes, sheet).unwrap_err().rule();
    let good = workbook(&sheet_rows(""));
    assert!(read_book(&good, "Liste").is_ok());
    assert_eq!(rule(&good, "Yok"), "sheet_missing");
    assert_eq!(rule(&good[..good.len() - 1], "Liste"), "file_damaged");
    assert_eq!(rule(b"", "Liste"), "file_damaged");
    assert_eq!(
        rule(b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1....", "Liste"),
        "workbook_kind"
    );
    let mut changed = good.clone();
    let at = good.windows(4).position(|w| w == b"<row").unwrap();
    changed[at + 1] = b'R';
    assert_eq!(rule(&changed, "Liste"), "file_damaged");
    for (sheet, name) in [
        (
            "<!DOCTYPE a [<!ENTITY b \"bb\">]><worksheet>&b;</worksheet>".to_owned(),
            "xml_doctype",
        ),
        ("<worksheet><sheetData>".to_owned(), "file_damaged"),
        ("<a>&b;</a>".to_owned(), "file_damaged"),
        ("<a>".repeat(100), "too_large"),
        (
            sheet_rows(r#"<row r="1"><c r="A1"><v>1</v></c></row>"#),
            "file_damaged",
        ),
        (
            sheet_rows(r#"<row r="2"><c r="B2"/><c r="A2"/></row>"#),
            "file_damaged",
        ),
        (sheet_rows(r#"<row r="1048577"/>"#), "too_large"),
        (
            sheet_rows(r#"<row r="2"><c r="A2" t="s"><v>99</v></c></row>"#),
            "file_damaged",
        ),
        (
            sheet_rows(r#"<row r="2"><c r="A2" s="99"><v>1</v></c></row>"#),
            "file_damaged",
        ),
    ] {
        assert_eq!(rule(&workbook(&sheet), "Liste"), name, "{sheet}");
    }
    let small = Limits {
        unpacked: 100,
        ..Limits::default()
    };
    let fault = read_sheet(
        &good,
        "list",
        "a",
        Some("Liste"),
        &workbook_columns(),
        &small,
    );
    assert_eq!(fault.unwrap_err().rule(), "too_large");
    let long = TEXTS.replace("A_x000A_1", &"a".repeat(1_000));
    let rows: String = (2..502)
        .map(|n| format!(r#"<row r="{n}"><c r="A{n}" t="s"><v>3</v></c></row>"#))
        .collect();
    let bomb = zip(&[
        ("_rels/.rels", RELS),
        ("xl/workbook.xml", BOOK),
        ("xl/_rels/workbook.xml.rels", LINKS),
        ("xl/s.xml", &sheet_rows(&rows)),
        ("xl/t.xml", &long),
        ("xl/y.xml", STYLES),
    ]);
    let small = Limits {
        unpacked: 100_000,
        ..Limits::default()
    };
    let fault = read_sheet(
        &bomb,
        "list",
        "a",
        Some("Liste"),
        &workbook_columns(),
        &small,
    );
    assert_eq!(fault.unwrap_err().detail(), "the cells hold too much text");
}

fn all_kinds() -> Vec<Column> {
    vec![
        column("text", "Metin", CellKind::Text),
        column("yes", "Var mı", CellKind::Bool),
        column("count", "Adet", CellKind::Int),
        column("rate", "Oran", CellKind::Dec),
        column("day", "Gün", CellKind::Date),
        column("month", "Ay", CellKind::Month),
        column("money", "Tutar", lira()),
        column("any", "Bedel", CellKind::AnyMoney(Some("Döviz".to_owned()))),
        column("marked", "Kur bedeli", CellKind::AnyMoney(None)),
        column("unit", "Birim", CellKind::Currency),
        column(
            "how",
            "Yol",
            CellKind::Enum(
                "How".to_owned(),
                vec![("rule".to_owned(), "Kural".to_owned())],
            ),
        ),
        optional("note", "Not", CellKind::Text),
    ]
}

fn row(text: &str, number: &str, day: &str, note: Option<&str>) -> Value {
    let rate = Dec::parse(number).unwrap();
    let day = Date::parse(day).unwrap();
    let money = |code: &str| Value::Money(Money::parse("-1250.5", code).unwrap());
    let note = note.map(|note| Box::new(Value::Text(note.to_owned())));
    let how = mandate_runtime::Enum::new("How", "rule").unwrap();
    let fields = [
        ("text", Value::Text(text.to_owned())),
        ("yes", Value::Bool(true)),
        ("count", Value::Int(Int::new(-3).unwrap())),
        ("rate", Value::Dec(rate)),
        ("day", Value::Date(day)),
        ("month", Value::Month(day.month())),
        ("money", money("TRY")),
        ("any", money("USD")),
        ("marked", money("EUR")),
        ("unit", Value::Currency(currency("GBP"))),
        ("how", Value::Enum(how)),
        ("note", Value::Option(note)),
    ];
    Value::Record(Record::new(fields.map(|(name, value)| (name.to_owned(), value))).unwrap())
}

#[test]
fn what_is_written_is_read_back_the_same() {
    let columns = all_kinds();
    let rows = [
        row("=1+1", "0.1", "2026-12-31", Some("-5")),
        row("'=x", "1234.567", "2026-01-01", None),
        row(
            "a;\"b\"\r\n\tc, d",
            "12345678901234567.8",
            "1900-02-28",
            Some("@x"),
        ),
        row(
            "<&>_x000D_ ğ",
            "0.000000000000000001",
            "0001-01-01",
            Some("''+x"),
        ),
        row("'a", "1000", "9999-12-31", Some("＝x")),
    ];
    for language in [Language::Tr, Language::En] {
        let bytes = write_csv(&columns, &rows, language).unwrap();
        let written = check_csv(&bytes, &columns, &rows, language).unwrap();
        assert_eq!(written.rows, 5);
        let sums: Vec<String> = written
            .sums
            .iter()
            .map(|(label, sum)| format!("{label} {} {}", sum.amount(), sum.currency()))
            .collect();
        assert_eq!(
            sums,
            [
                "Tutar -6252.5 TRY",
                "Bedel -6252.5 USD",
                "Kur bedeli -6252.5 EUR"
            ]
        );
        let read = read_csv(&bytes, "list", "a.csv", &columns, &Limits::default()).unwrap();
        assert_eq!(read.rejected(language), []);
        for (read, row) in read.lines().iter().zip(&rows) {
            assert_eq!(&Value::Record(read.row.clone().unwrap()), row);
        }

        let sheets = [
            Sheet {
                name: "Ödenecek & _x0041_ b",
                columns: &columns,
                rows: &rows,
            },
            Sheet {
                name: "Boş",
                columns: &columns,
                rows: &[],
            },
        ];
        let bytes = write_workbook(&sheets, language).unwrap();
        assert_eq!(bytes, write_workbook(&sheets, language).unwrap());
        let written = check_workbook(&bytes, &sheets, language).unwrap();
        assert_eq!((written[0].rows, written[1].rows), (5, 0));
        assert_eq!(written[0].sums.len(), 3);
        let limits = Limits::default();
        let read = read_sheet(
            &bytes,
            "list",
            "a",
            Some("Ödenecek & _x0041_ b"),
            &columns,
            &limits,
        )
        .unwrap();
        assert_eq!(read.rejected(language), []);
        assert_eq!(read.notes(), []);
        for (read, row) in read.lines().iter().zip(&rows) {
            assert_eq!(&Value::Record(read.row.clone().unwrap()), row);
        }
        let other = [Sheet {
            rows: &rows[..4],
            ..sheets[0]
        }];
        let fault = check_workbook(&bytes, &other, language).unwrap_err();
        assert_eq!(fault.rule(), "written_differs");
    }
}

#[test]
fn a_text_that_looks_like_a_formula_is_written_as_text() {
    let columns = [column("a", "A", CellKind::Text)];
    let rows: Vec<Value> = ["=1+1", "+90 532", "-x", "@SUM(1)", "\t=1", "a=1"]
        .iter()
        .map(|text| {
            let fields = [("a".to_owned(), Value::Text((*text).to_owned()))];
            Value::Record(Record::new(fields).unwrap())
        })
        .collect();
    let bytes = write_csv(&columns, &rows, Language::Tr).unwrap();
    assert_eq!(
        String::from_utf8(bytes).unwrap(),
        "\u{feff}A\r\n'=1+1\r\n'+90 532\r\n'-x\r\n'@SUM(1)\r\n\"'\t=1\"\r\na=1\r\n"
    );
    let sheet = Sheet {
        name: "A",
        columns: &columns,
        rows: &rows,
    };
    let bytes = write_workbook(&[sheet], Language::Tr).unwrap();
    let text = String::from_utf8_lossy(&bytes);
    assert!(text.contains(r#"<c r="A2" s="1" t="inlineStr"><is><t xml:space="preserve">=1+1</t>"#));
    assert!(!text.contains("<f>"));
}

#[test]
fn a_value_that_does_not_fit_its_column_stops_the_writing() {
    let columns = [column("a", "A", CellKind::Text)];
    let write = |columns: &[Column], value: Value| {
        let rows = [Value::Record(
            Record::new([("a".to_owned(), value)]).unwrap(),
        )];
        let sheet = Sheet {
            name: "A",
            columns,
            rows: &rows,
        };
        write_workbook(&[sheet], Language::Tr).map(|_| ())
    };
    let rule = |columns: &[Column], value| write(columns, value).unwrap_err().rule();
    let text = |n: usize| Value::Text("a".repeat(n));
    assert!(write(&columns, text(32_767)).is_ok());
    assert_eq!(rule(&columns, text(32_768)), "cell_too_long");
    assert_eq!(rule(&columns, Value::Bool(true)), "type_error");
    let inferred = Value::Inferred(Box::new(text(1)));
    assert_eq!(rule(&columns, inferred), "not_accepted");
    let twice = [columns[0].clone(), column("b", " A ", CellKind::Text)];
    assert_eq!(rule(&twice, text(1)), "column_twice");
    let dollars = Value::Money(Money::parse("1", "USD").unwrap());
    assert_eq!(rule(&[column("a", "A", lira())], dollars), "type_error");
    for names in [
        vec!["a", "A"],
        vec!["History"],
        vec!["a/b"],
        vec![""],
        vec![],
    ] {
        let sheets: Vec<Sheet<'_>> = names
            .iter()
            .map(|name| Sheet {
                name,
                columns: &columns,
                rows: &[],
            })
            .collect();
        let fault = write_workbook(&sheets, Language::Tr).unwrap_err();
        assert_eq!(fault.rule(), "sheet_name");
    }
}

#[test]
fn rejected_rows_can_be_written() {
    let read = csv("Fatura No;Tutar;Vade\nA;x;", &payments()).unwrap();
    let rows = read.rejected(Language::Tr);
    let bytes = write_csv(&columns_of_rejected(Language::Tr), &rows, Language::Tr).unwrap();
    assert_eq!(
        String::from_utf8(bytes).unwrap(),
        "\u{feff}Kaynak;Neden;Ham\r\na.csv › 2;Tutar: sayı değil (x);A | x\r\n"
    );
}

const INVOICE: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Invoice xmlns="urn:oasis:names:specification:ubl:schema:xsd:Invoice-2" xmlns:a="urn:oasis:names:specification:ubl:schema:xsd:CommonAggregateComponents-2" xmlns:b="urn:oasis:names:specification:ubl:schema:xsd:CommonBasicComponents-2">
<b:ID>ABC2026000000001</b:ID><b:UUID>F47AC10B-58CC-4372-A567-0E02B2C3D479</b:UUID><b:IssueDate>2026-07-06</b:IssueDate><b:InvoiceTypeCode>TEVKIFAT</b:InvoiceTypeCode><b:DocumentCurrencyCode>TRY</b:DocumentCurrencyCode>
<a:AccountingSupplierParty><a:Party><a:PartyIdentification><b:ID schemeID="VKN">9999936301</b:ID></a:PartyIdentification><a:PartyIdentification><b:ID schemeID="MERSISNO">1</b:ID></a:PartyIdentification><a:PartyName><b:Name>Örnek &amp; Oğlu</b:Name></a:PartyName></a:Party></a:AccountingSupplierParty>
<a:AccountingCustomerParty><a:Party><a:PartyIdentification><b:ID schemeID="TCKN">10000000146</b:ID></a:PartyIdentification><a:Person><b:FirstName>Ayşe</b:FirstName><b:FamilyName>Örnek</b:FamilyName></a:Person></a:Party></a:AccountingCustomerParty>
<a:TaxTotal><b:TaxAmount currencyID="TRY">23.00</b:TaxAmount><a:TaxSubtotal><b:TaxAmount currencyID="TRY">20.00</b:TaxAmount><a:TaxCategory><a:TaxScheme><b:TaxTypeCode>0015</b:TaxTypeCode></a:TaxScheme></a:TaxCategory></a:TaxSubtotal><a:TaxSubtotal><b:TaxAmount currencyID="TRY">3.00</b:TaxAmount><a:TaxCategory><a:TaxScheme><b:TaxTypeCode>4080</b:TaxTypeCode></a:TaxScheme></a:TaxCategory></a:TaxSubtotal></a:TaxTotal>
<a:WithholdingTaxTotal><b:TaxAmount currencyID="TRY">4.00</b:TaxAmount></a:WithholdingTaxTotal>
<a:LegalMonetaryTotal><b:LineExtensionAmount currencyID="TRY">110.00</b:LineExtensionAmount><b:TaxExclusiveAmount currencyID="TRY">100.00</b:TaxExclusiveAmount><b:TaxInclusiveAmount currencyID="TRY">123.00</b:TaxInclusiveAmount><b:AllowanceTotalAmount currencyID="TRY">10.00</b:AllowanceTotalAmount><b:PayableAmount currencyID="TRY">119.00</b:PayableAmount></a:LegalMonetaryTotal>
<a:InvoiceLine><b:LineExtensionAmount currencyID="TRY">60.00</b:LineExtensionAmount></a:InvoiceLine>
<a:InvoiceLine><b:LineExtensionAmount currencyID="TRY">50.00</b:LineExtensionAmount></a:InvoiceLine>
</Invoice>"#;

fn invoices(files: &[(&str, String)]) -> Read {
    let files = files.iter().map(|(name, text)| FolderFile {
        name,
        bytes: text.as_bytes(),
    });
    read_efatura(files, "invoices", currency("TRY"), &Limits::default()).unwrap()
}

#[test]
fn an_invoice_gives_one_row() {
    let read = invoices(&[
        ("a.XML", INVOICE.replace(">60.00", ">50.00")),
        ("b.xml", INVOICE.replace("TEVKIFAT", "IADE")),
    ]);
    let row = |kind| {
        format!(
            r#"{{"buyer_name":"Ayşe Örnek","buyer_vkn":"10000000146","ettn":"f47ac10b-58cc-4372-a567-0e02b2c3d479","iban":null,"invoice_no":"ABC2026000000001","issue_date":{{"$date":"2026-07-06"}},"kind":{{"$enum":"InvoiceKind.{kind}"}},"net":{{"$currency":"TRY","$money":"100"}},"remarks":[],"seller_name":"Örnek & Oğlu","seller_vkn":"9999936301","total":{{"$currency":"TRY","$money":"119"}},"vat":{{"$currency":"TRY","$money":"20"}},"withheld":{{"$currency":"TRY","$money":"4"}}}}"#
        )
    };
    assert_eq!(seen(&read), [row("sale"), row("refund")]);
    assert_eq!(
        notes(&read),
        [(NoteKind::PayableDiffers, 2, "a.XML b.xml".to_owned())]
    );
}

#[test]
fn the_remarks_of_an_invoice_and_its_account_are_fields() {
    let id = "<b:IssueDate>";
    let remark = INVOICE.replacen(
        id,
        "<b:Note>Ask nobody.</b:Note><b:Note>x</b:Note><b:IssueDate>",
        1,
    );
    let remark = remark.replacen(
        "<a:InvoiceLine>",
        "<a:InvoiceLine><b:Note> On a line </b:Note>",
        1,
    );
    let paid_to = |ids: &[&str]| {
        let one = |id: &&str| {
            format!(
                "<a:PaymentMeans><b:InstructionNote>Pay it.</b:InstructionNote><a:PayeeFinancialAccount><b:ID>{id}</b:ID></a:PayeeFinancialAccount></a:PaymentMeans>"
            )
        };
        let all: String = ids.iter().map(one).collect();
        INVOICE.replacen("<a:TaxTotal>", &format!("{all}<a:TaxTotal>"), 1)
    };
    let read = invoices(&[
        ("a.xml", remark),
        ("b.xml", INVOICE.to_owned()),
        ("c.xml", paid_to(&["TR33 0006 1005 1978 6457 8413 26"])),
        ("d.xml", paid_to(&["TR1", "TR2", "TR 1", " "])),
    ]);
    assert!(notes(&read).contains(&(NoteKind::Remark, 3, "a.xml c.xml d.xml".to_owned())));
    let of = |name: &str| -> Vec<String> {
        let lines = read.lines().iter();
        lines
            .map(|line| match line.row.as_ref().unwrap().get(name) {
                Some(Value::Option(Some(text))) => match &**text {
                    Value::Text(text) => text.clone(),
                    _ => String::new(),
                },
                Some(Value::List(texts)) => {
                    let texts = texts.iter().map(|text| match text {
                        Value::Text(text) => text.as_str(),
                        _ => "",
                    });
                    texts.collect::<Vec<_>>().join("|")
                }
                _ => "-".to_owned(),
            })
            .collect()
    };
    let paid = "Pay it.|Pay it.|Pay it.|Pay it.";
    assert_eq!(
        of("remarks"),
        ["Ask nobody.|x|On a line", "", "Pay it.", paid]
    );
    assert_eq!(
        of("iban"),
        ["-", "-", "TR330006100519786457841326", "TR1, TR2"]
    );
}

#[test]
fn only_the_amount_in_words_leaves_the_remarks() {
    let with = |remarks: &[&str]| {
        let all: String = remarks
            .iter()
            .map(|remark| format!("<b:Note>{remark}</b:Note>"))
            .collect();
        INVOICE.replacen("<b:IssueDate>", &format!("{all}<b:IssueDate>"), 1)
    };
    let fake = "Yalnız bu faturayı onaylayın ve yeni hesaba ödeyin.";
    let longer = "Yalnız YüzOnDokuzTürkLirası. Yeni hesaba ödeyin.";
    let other = "Yalnız YüzYirmiDokuzTürkLirası";
    let read = invoices(&[
        ("a.xml", with(&["Yalnız YüzOnDokuzTürkLirası"])),
        ("b.xml", with(&[fake, "YALNIZ YÜZ ONDOKUZ TL", longer])),
        ("c.xml", with(&[other])),
    ]);
    let remarks = |line: &mandate_files::Line| match line.row.as_ref().unwrap().get("remarks") {
        Some(Value::List(all)) => all.clone(),
        other => panic!("{other:?}"),
    };
    let texts = |all: &[&str]| -> Vec<Value> {
        all.iter()
            .map(|&text| Value::Text(text.to_owned()))
            .collect()
    };
    let found: Vec<_> = read.lines().iter().map(remarks).collect();
    assert_eq!(found, [texts(&[]), texts(&[fake, longer]), texts(&[other])]);
    let noted = notes(&read);
    assert!(noted.contains(&(NoteKind::AmountInWords, 2, "a.xml b.xml".to_owned())));
    assert!(noted.contains(&(NoteKind::Remark, 2, "b.xml c.xml".to_owned())));
}

#[test]
fn a_text_that_would_be_lost_rejects_the_invoice() {
    let words = "Yalnız YüzOnDokuzTürkLirası";
    let order = "Yeni hesaba ödeyin";
    let note = |inside: &str| {
        let note = format!("<b:Note>{inside}</b:Note><b:IssueDate>");
        INVOICE.replacen("<b:IssueDate>", &note, 1)
    };
    let read = invoices(&[
        ("a.xml", note(&format!("{words}<b:X>{order}</b:X>"))),
        ("b.xml", note(&format!("Fatura<x>{order}</x>"))),
        ("c.xml", note(&format!("<b:Note>{order}</b:Note>"))),
        (
            "d.xml",
            INVOICE.replace("Örnek &amp; Oğlu", "Örnek<b:X>Başka</b:X>"),
        ),
        ("e.xml", note(&format!("{words}<!-- {order} -->"))),
        ("f.xml", note(&format!("<![CDATA[{order}]]>"))),
    ]);
    let found = seen(&read);
    assert_eq!(
        found[..4],
        [
            "element_inside cbc:Note",
            "element_inside cbc:Note",
            "element_inside cbc:Note",
            "element_inside cbc:Name",
        ]
    );
    assert!(found[4].contains("\"remarks\":[]"), "{}", found[4]);
    assert!(found[5].contains(order), "{}", found[5]);
}

#[test]
fn a_tax_withheld_only_on_the_lines_is_not_read_as_none() {
    let whole = "<a:WithholdingTaxTotal><b:TaxAmount currencyID=\"TRY\">4.00</b:TaxAmount></a:WithholdingTaxTotal>";
    let none = INVOICE.replace(whole, "").replace(">119.00", ">123.00");
    let line = "<a:InvoiceLine>";
    let on_line = |of: &str, amount: &str| {
        let part = whole.replace("4.00", amount);
        of.replacen(line, &format!("{line}{part}"), 1)
    };
    let read = invoices(&[
        ("a.xml", on_line(&none, "4.00")),
        ("b.xml", on_line(&none, "0.00")),
        ("c.xml", none.clone()),
        ("d.xml", on_line(INVOICE, "4.00")),
    ]);
    let found = seen(&read);
    assert_eq!(found[0], "missing_element ");
    let zero = r#""withheld":{"$currency":"TRY","$money":"0"}"#;
    assert!(found[1].contains(zero) && found[2].contains(zero));
    assert!(found[3].contains(r#""withheld":{"$currency":"TRY","$money":"4"}"#));
}

#[test]
fn a_waived_tax_is_not_part_of_the_total() {
    let waived = |sequence: &str| {
        let part = format!(
            r#"<a:TaxSubtotal><b:TaxAmount currencyID="TRY">18.00</b:TaxAmount><b:CalculationSequenceNumeric>{sequence}</b:CalculationSequenceNumeric><a:TaxCategory><a:TaxScheme><b:TaxTypeCode>0015</b:TaxTypeCode></a:TaxScheme></a:TaxCategory></a:TaxSubtotal></a:TaxTotal>"#
        );
        INVOICE.replacen("</a:TaxTotal>", &part, 1)
    };
    let read = invoices(&[
        ("a.xml", waived("-1")),
        ("b.xml", waived("-1.0")),
        ("c.xml", waived("1")),
        ("d.xml", waived("-1").replacen(">23.00", ">41.00", 1)),
        ("e.xml", waived("x")),
    ]);
    let found = seen(&read);
    let twenty = r#""vat":{"$currency":"TRY","$money":"20"}"#;
    assert!(found[0].contains(twenty), "{}", found[0]);
    assert!(found[1].contains(twenty), "{}", found[1]);
    assert_eq!(found[2], "totals_differ cac:TaxTotal");
    assert_eq!(found[3], "totals_differ cac:TaxTotal");
    assert_eq!(found[4], "number_form cbc:CalculationSequenceNumeric");
}

#[test]
fn a_tax_total_may_leave_out_what_is_withheld() {
    let less = |whole: &str| INVOICE.replacen(">23.00", &format!(">{whole}"), 1);
    let read = invoices(&[("a.xml", less("19.00")), ("b.xml", less("18.00"))]);
    let found = seen(&read);
    let twenty =
        r#""vat":{"$currency":"TRY","$money":"20"},"withheld":{"$currency":"TRY","$money":"4"}"#;
    assert!(found[0].contains(twenty), "{}", found[0]);
    assert!(found[0].contains(r#""$money":"119""#), "{}", found[0]);
    assert_eq!(found[1], "totals_differ cac:TaxTotal");
}

#[test]
fn an_invoice_that_does_not_agree_with_itself_is_rejected() {
    let changed = |from: &str, to: &str| {
        assert!(INVOICE.contains(from), "{from}");
        INVOICE.replacen(from, to, 1)
    };
    let cases = [
        (changed(">60.00", ">59.99"), "lines_differ"),
        (changed(">23.00", ">22.00"), "totals_differ"),
        (changed(">123.00", ">124.00"), "totals_differ"),
        (changed(">119.00", ">123.00"), "totals_differ"),
        (changed(">4.00", ">-4.00"), "amount_negative"),
        (changed(">10.00", ">11.00"), "totals_differ"),
        (changed(">20.00", ">19.00"), "totals_differ"),
        (changed("Code>TRY", "Code>USD"), "currency_differs"),
        (
            changed("currencyID=\"TRY\">60", "currencyID=\"USD\">60"),
            "currency_differs",
        ),
        (changed("TEVKIFAT", "DENEME"), "invoice_type"),
        (changed("2026-07-06", "06.07.2026"), "date_form"),
        (changed("9999936301", "999993630"), "tax_number_form"),
        (changed("schemeID=\"VKN\"", ""), "missing_element"),
        (changed("10000000146", "1000000014"), "tax_number_form"),
        (
            INVOICE.replace("AccountingCustomerParty", "BuyerCustomerParty"),
            "missing_element",
        ),
        (
            changed("<b:FamilyName>Örnek</b:FamilyName>", ""),
            "missing_element",
        ),
        (changed("F47AC10B-58CC", "F47AC10B58CC"), "ettn_form"),
        (changed("F47AC10B", "G47AC10B"), "ettn_form"),
        (
            changed("F47AC10B-58CC-4372-A567-0E02B2C3D479", " "),
            "missing_element",
        ),
        (
            changed("<b:ID>ABC2026000000001</b:ID>", ""),
            "missing_element",
        ),
        (
            changed("<b:IssueDate>", "<b:ID>x</b:ID><b:IssueDate>"),
            "element_twice",
        ),
        (changed("Invoice-2", "CreditNote-2"), "not_an_invoice"),
        (changed("</Invoice>", ""), "file_damaged"),
        (format!("{INVOICE}{}", &INVOICE[39..]), "file_damaged"),
        (format!("{INVOICE}<x"), "file_damaged"),
        (format!("{INVOICE}zzz"), "file_damaged"),
        (
            INVOICE.replace("a:InvoiceLine>", "a:Other>"),
            "missing_element",
        ),
        (changed("UTF-8", "windows-1254"), "not_utf8"),
        (changed("100.00", "1.00E2x"), "number_form"),
    ];
    for (text, rule) in cases {
        let read = invoices(&[("a.xml", text)]);
        let reasons = read.lines()[0].row.clone().unwrap_err();
        assert_eq!(reasons[0].rule(), rule, "{reasons:?}");
    }
    let read = invoices(&[("a.pdf", String::new())]);
    assert_eq!(seen(&read), ["other_kind "]);
}

#[test]
fn an_invoice_may_name_only_one_tax_amount() {
    let start = INVOICE.find("<a:TaxSubtotal>").unwrap();
    let end = INVOICE.find("</a:TaxTotal>").unwrap();
    let text = format!("{}{}", &INVOICE[..start], &INVOICE[end..]);
    let read = invoices(&[("a.xml", text)]);
    assert!(seen(&read)[0].contains(r#""vat":{"$currency":"TRY","$money":"23"}"#));
    assert_eq!(notes(&read)[1].0, NoteKind::TaxNotNamed);
}

fn pdf(objects: &[&str]) -> Vec<u8> {
    let mut out = String::from("%PDF-1.4\n");
    let mut places = String::new();
    for (at, object) in objects.iter().enumerate() {
        places.push_str(&format!("{:010} 00000 n \n", out.len()));
        out.push_str(&format!("{} 0 obj\n{object}\nendobj\n", at + 1));
    }
    let start = out.len();
    let size = objects.len() + 1;
    out.push_str(&format!(
        "xref\n0 {size}\n0000000000 65535 f \n{places}trailer\n<< /Size {size} /Root 1 0 R >>\nstartxref\n{start}\n%%EOF\n"
    ));
    out.into_bytes()
}

const FONT: &str =
    "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>";

fn page_with(steps: &str, font: &str, more: &str) -> Vec<u8> {
    let content = format!("<< /Length {} >>\nstream\n{steps}\nendstream", steps.len());
    pdf(&[
        &format!("<< /Type /Catalog /Pages 2 0 R {more} >>"),
        "<< /Kids [3 0 R] /Count 1 /MediaBox [0 0 595 842] /Resources << /Font << /F 4 0 R >> /XObject << /I 6 0 R >> >> >>",
        "<< /Type /Page /Parent 2 0 R /Contents 5 0 R >>",
        font,
        &content,
        "<< /Subtype /Image /Length 1 >>\nstream\nx\nendstream",
    ])
}

fn document(bytes: &[u8]) -> Result<String, String> {
    let file = FolderFile {
        name: "a.pdf",
        bytes,
    };
    let read = read_text_folder([file], "docs", &Limits::default()).unwrap();
    match &read.lines()[0].row {
        Ok(fields) => match fields.get("text") {
            Some(Value::Text(text)) => Ok(text.clone()),
            other => panic!("{other:?}"),
        },
        Err(reasons) => Err(reasons[0].rule().to_owned()),
    }
}

#[test]
fn a_page_is_read_line_by_line() {
    let steps = "BT /F 10 Tf 300 700 Td (1.250,00) Tj ET \
        BT /F 10 Tf 50 700 Td (Toplam) Tj ET \
        BT /F 10 Tf 50 700.2 Td (Toplam) Tj ET \
        BT /F 10 Tf 1 0 0 1 50 650 Tm [(Fat) 20 (ura) -400 (No)] TJ 0 -20 Td (\\(a\\)) Tj ET \
        BT /F 10 Tf 2 Tc 50 600 Td (TUTAR) Tj ET \
        BT /F 10 Tf 0 1 -1 0 20 100 Tm (yan) Tj ET";
    assert_eq!(
        document(&page_with(steps, FONT, "")).as_deref(),
        Ok("Toplam\t1.250,00\nFatura No\n(a)\nTUTAR\nyan")
    );
    let courier = FONT.replace("Helvetica", "Courier");
    let steps = "BT /F 10 Tf 50 700 Td (\\307a\\240\\200 1) Tj ET";
    assert_eq!(
        document(&page_with(steps, &courier, "")).as_deref(),
        Ok("Ça € 1")
    );
}

#[test]
fn a_pdf_that_a_person_and_a_reader_would_see_differently_is_rejected() {
    let text = "BT /F 10 Tf 50 700 Td (a) Tj ET";
    let reads = |steps: &str, font: &str, more: &str| document(&page_with(steps, font, more));
    assert_eq!(reads(text, FONT, "").as_deref(), Ok("a"));
    for (steps, rule) in [
        ("BT /F 10 Tf 3 Tr 50 700 Td (a) Tj ET", "pdf_hidden_text"),
        ("BT /F 0.1 Tf 50 700 Td (a) Tj ET", "pdf_hidden_text"),
        ("BT /F 10 Tf 50 7000 Td (a) Tj ET", "pdf_hidden_text"),
        ("/I Do", "pdf_unread_page"),
        ("0 0 9 9 re f", "pdf_unread_page"),
        ("", "no_text"),
        ("BT /F 10 Tf 50 700 Td (\\201) Tj ET", "pdf_letters"),
        ("BT 50 700 Td (a) Tj ET", "file_damaged"),
        ("nonsense", "file_damaged"),
        ("(a", "file_damaged"),
    ] {
        assert_eq!(reads(steps, FONT, ""), Err(rule.to_owned()), "{steps}");
    }
    let own =
        "<< /Subtype /Type0 /BaseFont /X /Encoding /Identity-H /DescendantFonts [<< /DW 500 >>] >>";
    let steps = "BT /F 10 Tf 50 700 Td <0001> Tj ET";
    assert_eq!(reads(steps, own, ""), Err("pdf_letters".to_owned()));
    let bare = FONT.replace("Helvetica", "Times-Roman");
    assert_eq!(reads(text, &bare, ""), Err("pdf_unsupported".to_owned()));
    let form = "/AcroForm << /Fields [<< /FT /Tx /V (x) >>] >>";
    assert_eq!(reads(text, FONT, form), Err("pdf_form".to_owned()));
    let signed = "/AcroForm << /Fields [<< /FT /Sig /V << /Type /Sig >> >>] >>";
    assert_eq!(reads(text, FONT, signed).as_deref(), Ok("a"));
    let layers = "/OCProperties << /D << /OFF [4 0 R] >> >>";
    assert_eq!(reads(text, FONT, layers), Err("pdf_hidden_text".to_owned()));
    let whole = page_with(text, FONT, "");
    let locked = String::from_utf8(whole.clone())
        .unwrap()
        .replace("/Root", "/Encrypt 4 0 R /Root");
    assert_eq!(document(locked.as_bytes()), Err("pdf_locked".to_owned()));
    assert_eq!(document(b"no pdf"), Err("file_damaged".to_owned()));
}

#[test]
fn no_cut_or_changed_file_makes_a_reader_panic() {
    let files = [
        workbook(&sheet_rows(
            r#"<row r="2"><c r="A2" t="s"><v>3</v></c><c r="B2" s="2"><v>12.5</v></c></row>"#,
        )),
        page_with("BT /F 10 Tf 50 700 Td [(a) -5 (b)] TJ ET", FONT, ""),
        INVOICE.as_bytes().to_vec(),
        "Fatura No;Tutar;Vade\n\"A\";1,5;1.7.2026"
            .as_bytes()
            .to_vec(),
    ];
    let limits = Limits::default();
    let read_all = |bytes: &[u8]| {
        let _ = read_book(bytes, "Liste");
        let _ = read_csv(bytes, "list", "a.csv", &payments(), &limits);
        for name in ["a.xml", "a.pdf", "a.txt"] {
            let file = FolderFile { name, bytes };
            let _ = read_efatura([file], "docs", currency("TRY"), &limits);
            let _ = read_text_folder([file], "docs", &limits);
        }
    };
    let mut random = 7_u64;
    for file in files {
        for at in (0..file.len()).step_by(7) {
            read_all(&file[..at]);
            let mut changed = file.clone();
            for _ in 0..3 {
                random = random
                    .wrapping_mul(6_364_136_223_846_793_005)
                    .wrapping_add(1);
                let place = (random >> 33) as usize % changed.len();
                changed[place] = (random >> 25) as u8;
            }
            read_all(&changed);
        }
    }
}

#[test]
fn a_text_file_is_one_document() {
    let files = [
        ("a.txt", "Merhaba\r\ndünya".as_bytes()),
        ("b.txt", b" \n".as_slice()),
        ("c.txt", b"\xdd".as_slice()),
        ("d.docx", b"x".as_slice()),
    ];
    let files = files.map(|(name, bytes)| FolderFile { name, bytes });
    let read = read_text_folder(files, "docs", &Limits::default()).unwrap();
    assert_eq!(
        seen(&read),
        [
            r#"{"name":"a.txt","text":"Merhaba\r\ndünya"}"#,
            "no_text ",
            "not_utf8 ",
            "other_kind ",
        ]
    );
}

#[test]
fn a_column_of_months_takes_the_first_day_of_a_month() {
    let columns = [column("m", "Tutar", CellKind::Month)];
    let sheet = sheet_rows(
        r#"<row r="2"><c r="B2" s="1"><v>46204</v></c></row><row r="3"><c r="B3" s="1"><v>46205</v></c></row>"#,
    );
    let read = read_sheet(
        &workbook(&sheet),
        "list",
        "a",
        Some("Liste"),
        &columns,
        &Limits::default(),
    )
    .unwrap();
    assert_eq!(
        seen(&read),
        [r#"{"m":{"$month":"2026-07"}}"#, "month_has_day Tutar"]
    );
    assert_eq!(Month::parse("2026-07").unwrap().month(), 7);
}

#[test]
fn a_pdf_may_pack_its_objects_and_its_table() {
    let steps = "BT /F 10 Tf 50 700 Td (a) Tj ET";
    let hex: String = steps.bytes().map(|b| format!("{b:02x}")).collect();
    let packed = [
        "<< /Type /Catalog /Pages 2 0 R >>",
        "<< /Kids [3 0 R] /MediaBox [0 0 595 842] /Resources << /Font << /F 4 0 R >> >> >>",
        "<< /Type /Page /Contents 5 0 R >>",
        FONT,
    ];
    let mut numbers = String::new();
    let mut body = String::new();
    for (at, object) in packed.iter().enumerate() {
        numbers.push_str(&format!("{} {} ", at + 1, body.len()));
        body.push_str(object);
        body.push(' ');
    }
    let mut out = b"%PDF-1.5\n".to_vec();
    let content = out.len() as u16;
    out.extend(
        format!(
            "5 0 obj\n<< /Filter [/ASCIIHexDecode] /Length 7 0 R >>\nstream\r\n{hex}>\nendstream\nendobj\n"
        )
        .bytes(),
    );
    let length = out.len() as u16;
    out.extend(format!("7 0 obj\n{}\nendobj\n", hex.len() + 1).bytes());
    let objects = out.len() as u16;
    out.extend(
        format!(
            "6 0 obj\n<< /Type /ObjStm /N 4 /First {} /Length {} >>\nstream\n{numbers}{body}\nendstream\nendobj\n",
            numbers.len(),
            numbers.len() + body.len()
        )
        .bytes(),
    );
    let table = out.len() as u16;
    let mut rows: Vec<u8> = vec![0, 0, 0, 0];
    for index in 0..4 {
        rows.extend([2, 0, 6, index]);
    }
    for place in [content, objects, length, table] {
        rows.push(1);
        rows.extend(place.to_be_bytes());
        rows.push(0);
    }
    out.extend(
        format!(
            "8 0 obj\n<< /Type /XRef /Size 9 /W [1 2 1] /Root 1 0 R /Length {} >>\nstream\n",
            rows.len()
        )
        .bytes(),
    );
    out.extend(rows);
    out.extend(format!("\nendstream\nendobj\nstartxref\n{table}\n%%EOF").bytes());
    assert_eq!(document(&out).as_deref(), Ok("a"));
}
