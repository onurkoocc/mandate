//! The files of a person: CSV, workbooks, e-invoices, pages of text and PDF.

use mandate_files::{
    CellKind, Column, FileFault, FolderFile, Language, Limits, Others, Read, Sheet, check_csv,
    check_workbook, read_csv, read_efatura, read_sheet, read_text_folder, write_csv,
    write_workbook,
};
use mandate_runtime::Currency;

use crate::harness::{fuzz, same};
use crate::zip::zip;

fn limits() -> Limits {
    Limits {
        file: 1 << 20,
        unpacked: 4 << 20,
        rows: 20_000,
        cells: 100_000,
        steps: 100_000,
        ..Limits::default()
    }
}

fn columns() -> Vec<Column> {
    let lira = Currency::parse("TRY").unwrap();
    let choice = [("pay", "Öde"), ("dispute", "İtiraz")];
    let choice = choice
        .map(|(name, label)| (name.to_owned(), label.to_owned()))
        .into();
    [
        ("Fatura No", CellKind::Text, false),
        ("Tutar", CellKind::Money(lira), false),
        ("Ücret", CellKind::AnyMoney(Some("Birim".to_owned())), true),
        ("Vade", CellKind::Date, true),
        ("Ay", CellKind::Month, true),
        ("Adet", CellKind::Int, true),
        ("Oran", CellKind::Dec, true),
        ("Acil", CellKind::Bool, true),
        ("Karar", CellKind::Enum("Choice".to_owned(), choice), true),
        ("Para", CellKind::Currency, true),
    ]
    .into_iter()
    .enumerate()
    .map(|(at, (label, kind, optional))| Column {
        field: format!("f{at}"),
        label: label.to_owned(),
        others: Others::default(),
        kind,
        optional,
    })
    .collect()
}

/// Every line is in one of the two sets, and says why when it is rejected.
fn is_whole(read: &Read) -> Result<(), String> {
    let (rows, rejected) = (read.rows(), read.rejected(Language::En));
    same("the lines", rows.len() + rejected.len(), read.lines().len())?;
    let silent = read
        .lines()
        .iter()
        .any(|line| line.row.as_ref().is_err_and(Vec::is_empty));
    same("a rejected line without a reason", silent, false)
}

/// The check of a written file adds up its amounts, and refuses the file when
/// the total is too great for an amount.
fn total_or(checked: Result<usize, FileFault>, rows: usize) -> Result<usize, FileFault> {
    match checked {
        Err(fault) if fault.rule() == "overflow" => Ok(rows),
        other => other,
    }
}

#[test]
fn a_csv_file_is_read_or_refused() {
    let seeds: Vec<Vec<u8>> = [
        "Fatura No;Tutar;Ücret;Birim;Vade;Ay;Adet;Oran;Acil;Karar;Para\nA-1;1.250,50;12;USD;31.12.2026;2026-12;3;0,2;evet;Öde;EUR\n\"B;2\";\"7,00 TL\";;;;;;;;;\n",
        "sep=,\r\nFatura No,Tutar,Ücret,Birim,Vade,Ay,Adet,Oran,Acil,Karar,Para\r\n'=1,\"1.234,56\",,,2026-12-31,,,,no,İtiraz,\r\n",
        "\u{feff}Liste\n\nPara\tKarar\tAcil\tOran\tAdet\tAy\tVade\tBirim\tÜcret\tTutar\tFatura No\nTL\t\t\t1.5\t-4\t\t\t₺\t5\t12\t\"a\"\"b\nc\"\n",
    ]
    .map(|text| text.as_bytes().to_vec())
    .into();
    let columns = columns();
    fuzz("csv", &seeds, |input| {
        let Ok(read) = read_csv(input, "list", "a.csv", &columns, &limits()) else {
            return Ok(());
        };
        is_whole(&read)?;
        let rows = read.rows();
        let Ok(bytes) = write_csv(&columns, &rows, Language::Tr) else {
            return Ok(());
        };
        let checked = check_csv(&bytes, &columns, &rows, Language::Tr);
        same(
            "the rows written",
            total_or(checked.map(|w| w.rows), rows.len()),
            Ok(rows.len()),
        )
    });
}

/// The parts of a workbook as one text, so that damage meets their content
/// and not the check sums of the packing.
const PART: &[u8] = b"\n=== ";

fn packed(input: &[u8]) -> Vec<u8> {
    let mut parts = Vec::new();
    let mut rest = input;
    while let Some(at) = rest.windows(PART.len()).position(|w| w == PART) {
        rest = &rest[at + PART.len()..];
        let end = rest
            .windows(PART.len())
            .position(|w| w == PART)
            .unwrap_or(rest.len());
        let part = &rest[..end];
        let line = part.iter().position(|b| *b == b'\n').unwrap_or(part.len());
        let name = String::from_utf8_lossy(&part[..line]).into_owned();
        parts.push((name, part[line..].to_vec()));
    }
    let parts: Vec<(&str, &[u8])> = parts.iter().map(|(n, b)| (n.as_str(), &b[..])).collect();
    zip(&parts)
}

const BOOK: &str = r##"
=== _rels/.rels
<Relationships><Relationship Id="r1" Type="x/officeDocument" Target="xl/workbook.xml"/></Relationships>
=== xl/workbook.xml
<workbook xmlns:r="r"><workbookPr date1904="0"/><sheets><sheet name="Liste" sheetId="1" r:id="r1"/></sheets></workbook>
=== xl/_rels/workbook.xml.rels
<Relationships><Relationship Id="r1" Type="x/worksheet" Target="/xl/s.xml"/><Relationship Id="r2" Type="x/sharedStrings" Target="t.xml"/><Relationship Id="r3" Type="x/styles" Target="./y.xml"/></Relationships>
=== xl/t.xml
<sst><si><t>Fatura No</t></si><si><r><t>Tu</t></r><r><t>tar</t></r></si><si><t xml:space="preserve">Ücret </t></si><si><t>Birim</t></si><si><t>Vade</t></si><si><t>Ay</t></si><si><t>Adet</t></si><si><t>Oran</t></si><si><t>Acil</t></si><si><t>Karar</t></si><si><t>Para</t></si><si><t>A_x000A_1 &amp; ş</t></si></sst>
=== xl/y.xml
<styleSheet><numFmts><numFmt numFmtId="164" formatCode="dd\.mm\.yyyy"/><numFmt numFmtId="165" formatCode="#,##0.00\ [$€-407]"/><numFmt numFmtId="166" formatCode="0000"/></numFmts><cellXfs><xf numFmtId="0"/><xf numFmtId="164"/><xf numFmtId="4"/><xf numFmtId="165"/><xf numFmtId="166"/></cellXfs></styleSheet>
=== xl/s.xml
<worksheet><cols><col min="3" max="3" hidden="1"/></cols><sheetData><row r="1"><c r="A1" t="s"><v>0</v></c><c r="B1" t="s"><v>1</v></c><c r="C1" t="s"><v>2</v></c><c r="D1" t="s"><v>3</v></c><c r="E1" t="s"><v>4</v></c><c r="F1" t="s"><v>5</v></c><c r="G1" t="s"><v>6</v></c><c r="H1" t="s"><v>7</v></c><c r="I1" t="s"><v>8</v></c><c r="J1" t="s"><v>9</v></c><c r="K1" t="s"><v>10</v></c></row><row r="2"><c r="A2" t="s"><v>11</v></c><c r="B2" s="2"><v>70763.940000000002</v></c><c r="C2" s="3"><v>5</v></c><c r="D2" t="inlineStr"><is><t>EUR</t></is></c><c r="E2" s="1"><v>46387</v></c><c r="F2" t="str"><f>"a"</f><v>2026-12</v></c><c r="G2"><v>3</v></c><c r="H2"><v>0.2</v></c><c r="I2" t="b"><v>1</v></c></row><row r="3" hidden="1"><c r="A3" s="4"><v>12</v></c><c r="B3" t="e"><v>#N/A</v></c></row></sheetData><mergeCells><mergeCell ref="A5:B6"/></mergeCells></worksheet>"##;

fn hold_workbook(input: &[u8]) -> Result<(), String> {
    let columns = columns();
    let read = read_sheet(input, "list", "a.xlsx", Some("Liste"), &columns, &limits());
    let Ok(read) = read else {
        return Ok(());
    };
    is_whole(&read)?;
    let rows = read.rows();
    let sheets = [Sheet {
        name: "Sonuç",
        columns: &columns,
        rows: &rows,
    }];
    let Ok(bytes) = write_workbook(&sheets, Language::Tr) else {
        return Ok(());
    };
    let checked = check_workbook(&bytes, &sheets, Language::Tr);
    same(
        "the rows written",
        total_or(checked.map(|w| w[0].rows), rows.len()),
        Ok(rows.len()),
    )
}

#[test]
fn a_workbook_is_read_or_refused() {
    let book = BOOK.as_bytes().to_vec();
    let columns = columns();
    let read = read_sheet(
        &packed(&book),
        "list",
        "a.xlsx",
        Some("Liste"),
        &columns,
        &limits(),
    );
    assert_eq!(read.map(|read| read.lines().len()).unwrap(), 2);
    fuzz("workbook_parts", std::slice::from_ref(&book), |input| {
        hold_workbook(&packed(input))
    });
    let written = write_workbook(
        &[Sheet {
            name: "Liste",
            columns: &columns,
            rows: &[],
        }],
        Language::Tr,
    );
    fuzz(
        "workbook",
        &[packed(&book), written.unwrap()],
        hold_workbook,
    );
}

const INVOICE: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Invoice xmlns="urn:oasis:names:specification:ubl:schema:xsd:Invoice-2" xmlns:a="urn:oasis:names:specification:ubl:schema:xsd:CommonAggregateComponents-2" xmlns:b="urn:oasis:names:specification:ubl:schema:xsd:CommonBasicComponents-2">
<b:ID>MDX2026000000001</b:ID><b:UUID>00000000-0000-4000-8000-000000000001</b:UUID><b:IssueDate>2026-07-06</b:IssueDate><b:InvoiceTypeCode>TEVKIFAT</b:InvoiceTypeCode><b:Note><![CDATA[a < b]]></b:Note><b:DocumentCurrencyCode>TRY</b:DocumentCurrencyCode>
<a:AccountingSupplierParty><a:Party><a:PartyIdentification><b:ID schemeID="VKN">9999999999</b:ID></a:PartyIdentification><a:PartyName><b:Name>Zorbelen &amp; Tavrika</b:Name></a:PartyName></a:Party></a:AccountingSupplierParty>
<a:AccountingCustomerParty><a:Party><a:PartyIdentification><b:ID schemeID="VKN">9999999998</b:ID></a:PartyIdentification><a:PartyName><b:Name>Kumdoru</b:Name></a:PartyName></a:Party></a:AccountingCustomerParty>
<a:TaxTotal><b:TaxAmount currencyID="TRY">23.00</b:TaxAmount><a:TaxSubtotal><b:TaxAmount currencyID="TRY">20.00</b:TaxAmount><a:TaxCategory><a:TaxScheme><b:TaxTypeCode>0015</b:TaxTypeCode></a:TaxScheme></a:TaxCategory></a:TaxSubtotal><a:TaxSubtotal><b:TaxAmount currencyID="TRY">3.00</b:TaxAmount><a:TaxCategory><a:TaxScheme><b:TaxTypeCode>4080</b:TaxTypeCode></a:TaxScheme></a:TaxCategory></a:TaxSubtotal></a:TaxTotal>
<a:WithholdingTaxTotal><b:TaxAmount currencyID="TRY">4.00</b:TaxAmount></a:WithholdingTaxTotal>
<a:LegalMonetaryTotal><b:LineExtensionAmount currencyID="TRY">110.00</b:LineExtensionAmount><b:TaxExclusiveAmount currencyID="TRY">100.00</b:TaxExclusiveAmount><b:TaxInclusiveAmount currencyID="TRY">123.00</b:TaxInclusiveAmount><b:AllowanceTotalAmount currencyID="TRY">10.00</b:AllowanceTotalAmount><b:PayableAmount currencyID="TRY">119.00</b:PayableAmount></a:LegalMonetaryTotal>
<a:InvoiceLine><b:LineExtensionAmount currencyID="TRY">60.00</b:LineExtensionAmount></a:InvoiceLine>
<a:InvoiceLine><b:LineExtensionAmount currencyID="TRY">50.00</b:LineExtensionAmount></a:InvoiceLine>
</Invoice>"#;

#[test]
fn an_e_invoice_is_read_or_refused() {
    let lira = Currency::parse("TRY").unwrap();
    fuzz("e_invoice", &[INVOICE.as_bytes().to_vec()], |bytes| {
        let file = FolderFile {
            name: "a.xml",
            bytes,
        };
        let read = read_efatura([file], "list", lira, &limits()).map_err(|e| e.to_string())?;
        same("the lines", read.lines().len(), 1)?;
        is_whole(&read)
    });
}

fn pdf(objects: &[&str]) -> Vec<u8> {
    let mut out = String::from("%PDF-1.4\n");
    let mut places = String::new();
    for (at, object) in objects.iter().enumerate() {
        places.push_str(&format!("{:010} 00000 n \n", out.len()));
        out.push_str(&format!("{} 0 obj\n{object}\nendobj\n", at + 1));
    }
    let (start, size) = (out.len(), objects.len() + 1);
    out.push_str(&format!(
        "xref\n0 {size}\n0000000000 65535 f \n{places}trailer\n<< /Size {size} /Root 1 0 R >>\nstartxref\n{start}\n%%EOF\n"
    ));
    out.into_bytes()
}

#[test]
fn a_page_is_read_or_refused() {
    let steps = "q 1 0 0 1 0 0 cm BT /F 10 Tf 300 700 Td (1.250,00) Tj ET BT /F 10 Tf 50 700 Td [(To) -5 (plam)] TJ 0 -14 Td <4142> ' ET Q";
    let content = format!("<< /Length {} >>\nstream\n{steps}\nendstream", steps.len());
    let page = pdf(&[
        "<< /Type /Catalog /Pages 2 0 R >>",
        "<< /Kids [3 0 R] /Count 1 /MediaBox [0 0 595 842] /Resources << /Font << /F 4 0 R >> >> >>",
        "<< /Type /Page /Parent 2 0 R /Contents 5 0 R >>",
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding << /BaseEncoding /WinAnsiEncoding /Differences [65 /Scedilla] >> >>",
        &content,
    ]);
    for (target, name, seeds) in [
        ("pdf", "a.pdf", vec![page]),
        (
            "text",
            "a.txt",
            vec![
                "Fatura\r\nşğı 1,5".as_bytes().to_vec(),
                b"\xff\xfeA\0\n\0".to_vec(),
            ],
        ),
    ] {
        fuzz(target, &seeds, |bytes| {
            let read = read_text_folder([FolderFile { name, bytes }], "list", &limits());
            let read = read.map_err(|e| e.to_string())?;
            same("the lines", read.lines().len(), 1)?;
            is_whole(&read)
        });
    }
}
