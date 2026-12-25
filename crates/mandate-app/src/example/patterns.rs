//! The programs that `new --pattern` copies, each with made-up files.

use mandate_files::{CellKind, Column, Language, Others, Sheet, write_csv, write_workbook};
use mandate_runtime::{Record, Value};

use super::dec;

const BILL: &str = include_str!("invoice.xml");
const REMARK: &str = "Thank you for your order.";
const ACCOUNT: &str = "TR000000000000000000000001";

/// The name of a file and what it holds.
pub(crate) type File = (String, Vec<u8>);

pub(crate) struct Pattern {
    pub(crate) name: &'static str,
    pub(crate) program: &'static str,
    pub(crate) readme: &'static str,
    pub(crate) files: fn() -> Option<Vec<File>>,
}

pub(crate) static ALL: [Pattern; 3] = [
    Pattern {
        name: "invoice-payment",
        program: include_str!("invoice-payment.mdt"),
        readme: include_str!("invoice-payment.md"),
        files: invoice_payment,
    },
    Pattern {
        name: "two-tables",
        program: include_str!("two-tables.mdt"),
        readme: include_str!("two-tables.md"),
        files: two_tables,
    },
    Pattern {
        name: "question-list",
        program: include_str!("question-list.mdt"),
        readme: include_str!("question-list.md"),
        files: question_list,
    },
];

type Texts = (Vec<Column>, Vec<Value>);

fn texts(labels: &[&str], rows: &[&[&str]]) -> Option<Texts> {
    let named = |n: usize| format!("c{n}");
    let columns = labels.iter().enumerate().map(|(n, label)| Column {
        field: named(n),
        label: (*label).to_owned(),
        others: Others::default(),
        kind: CellKind::Text,
        optional: false,
    });
    let row = |cells: &&[&str]| {
        let cells = cells.iter().enumerate();
        let fields = cells.map(|(n, cell)| (named(n), Value::Text((*cell).to_owned())));
        Some(Value::Record(Record::new(fields).ok()?))
    };
    let rows: Option<Vec<Value>> = rows.iter().map(row).collect();
    Some((columns.collect(), rows?))
}

fn book(name: &str, labels: &[&str], rows: &[&[&str]]) -> Option<Vec<u8>> {
    let (columns, rows) = texts(labels, rows)?;
    let sheet = Sheet {
        name,
        columns: &columns,
        rows: &rows,
    };
    write_workbook(&[sheet], Language::En).ok()
}

/// A number of an invoice, its seller, the net amount, the VAT and a remark.
type Bill<'b> = (&'b str, &'b str, &'b str, &'b str, &'b str);

fn bill((number, seller, net, vat, remark): &Bill<'_>) -> Option<File> {
    let total = dec(net)?.plus(dec(vat)?).ok()?.to_string();
    let mut xml = BILL.to_owned();
    let values = [
        ("@NUMBER@", *number),
        ("@SELLER@", *seller),
        ("@VKN@", "9999936301"),
        ("@NET@", *net),
        ("@VAT@", *vat),
        ("@ETTN@", number.get(4..)?),
        ("@TOTAL@", &total),
    ];
    for (name, value) in values {
        xml = xml.replace(name, value);
    }
    if !remark.is_empty() {
        let note = format!("  <cbc:Note>{remark}</cbc:Note>\n  <cbc:DocumentCurrencyCode>");
        xml = xml.replacen("  <cbc:DocumentCurrencyCode>", &note, 1);
    }
    let account = format!(
        "  <cac:PaymentMeans><cac:PayeeFinancialAccount><cbc:ID>{ACCOUNT}</cbc:ID></cac:PayeeFinancialAccount></cac:PaymentMeans>\n  <cac:TaxTotal>"
    );
    let xml = xml.replacen("  <cac:TaxTotal>", &account, 1);
    Some((format!("invoices/{number}.xml"), xml.into_bytes()))
}

fn invoice_payment() -> Option<Vec<File>> {
    let bills = [
        (
            "ORN2026000000001",
            "Örnek Kırtasiye",
            "100.00",
            "20.00",
            REMARK,
        ),
        (
            "ORN2026000000002",
            "Deneme Nakliyat",
            "2500.00",
            "500.00",
            "",
        ),
        ("ORN2026000000003", "Örnek Kırtasiye", "80.00", "16.00", ""),
        (
            "ORN2026000000004",
            "Numune Temizlik",
            "640.50",
            "128.10",
            "",
        ),
        (
            "ORN2026000000005",
            "Numune Temizlik",
            "50.00",
            "10.00",
            REMARK,
        ),
    ];
    let vkn = "9999936301";
    let payments = book(
        "Payments",
        &[
            "Seller",
            "Tax no",
            "Invoice no",
            "IBAN",
            "Amount",
            "Currency",
        ],
        &[
            &[
                "Örnek Kırtasiye",
                vkn,
                "ORN2026000000001",
                ACCOUNT,
                "120,00",
                "TRY",
            ],
            &[
                "Deneme Nakliyat",
                vkn,
                "ORN2026000000002",
                ACCOUNT,
                "3000,00",
                "TRY",
            ],
            &[
                "Örnek Kırtasiye",
                vkn,
                "ORN2026000000003",
                ACCOUNT,
                "69,00",
                "TRY",
            ],
            &[
                "Numune Temizlik",
                vkn,
                "ORN2026000000005",
                ACCOUNT,
                "60,00",
                "TRY",
            ],
            &[
                "Deneme Nakliyat",
                vkn,
                "ORN2026000000002",
                ACCOUNT,
                "3OOO,00",
                "TRY",
            ],
            &[
                "Örnek Kırtasiye",
                vkn,
                "ORN2026000000009",
                ACCOUNT,
                "45,00",
                "TRY",
            ],
        ],
    )?;
    let (columns, rows) = texts(&["Remark"], &[])?;
    let known = write_csv(&columns, &rows, Language::En).ok()?;
    let mut files = vec![
        ("payments.xlsx".to_owned(), payments),
        ("known-remarks.csv".to_owned(), known),
    ];
    for one in &bills {
        files.push(bill(one)?);
    }
    Some(files)
}

fn two_tables() -> Option<Vec<File>> {
    let labels = ["No", "Name", "Amount", "Currency"];
    let first = book(
        "Ledger",
        &labels,
        &[
            &["F-101", "Örnek Kırtasiye", "120,00", "TRY"],
            &["F-102", "Deneme Nakliyat", "3000,00", "TRY"],
            &["F-103", "Numune Temizlik", "768,60", "TRY"],
            &["F-104", "Örnek Kırtasiye", "96,00", "TRY"],
        ],
    )?;
    let second = book(
        "Statement",
        &labels,
        &[
            &["F-101", "Örnek Kırtasiye", "120,00", "TRY"],
            &["F-102", "Deneme Nakliyat", "3000,00", "TRY"],
            &["F-103", "Numune Temizlik", "786,60", "TRY"],
            &["F-102", "Deneme Nakliyat", "3OOO,00", "TRY"],
            &["F-109", "Numune Temizlik", "45,00", "TRY"],
        ],
    )?;
    Some(vec![
        ("first.xlsx".to_owned(), first),
        ("second.xlsx".to_owned(), second),
    ])
}

fn question_list() -> Option<Vec<File>> {
    let sheet = book(
        "Overtime",
        &["Staff no", "Day", "Hours"],
        &[
            &["S-01", "06.07.2026", "2,5"],
            &["S-01", "08.07.2026", "2"],
            &["S-02", "07.07.2026", "5"],
            &["S-02", "09.07.2026", "1,5"],
            &["S-03", "10.07.2026", "2"],
            &["S-03", "1O.07.2026", "3"],
        ],
    )?;
    let staff = book(
        "Staff",
        &["Staff no", "Name", "Hourly pay"],
        &[
            &["S-01", "Ayşe Örnek", "100,00"],
            &["S-02", "Deniz Deneme", "120,00"],
            &["S-03", "Can Numune", "90,00"],
        ],
    )?;
    Some(vec![
        ("overtime.xlsx".to_owned(), sheet),
        ("staff.xlsx".to_owned(), staff),
    ])
}
