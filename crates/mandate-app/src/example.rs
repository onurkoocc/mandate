mod patterns;

use std::path::Path;

use mandate_files::{CellKind, Column, Language, Others, Sheet, write_workbook};
use mandate_runtime::{Currency, Date, Dec, Money, Record, Value};

use crate::home::Home;
use crate::local::Local;
use crate::program::locked;
use crate::say::Fail;

const PROGRAM: &str = include_str!("example/match-invoices.mdt");
const README: &str = include_str!("example/README.md");
const INVOICE: &str = include_str!("example/invoice.xml");

/// The number, the seller and its tax number, the net amount and the VAT.
const INVOICES: [(&str, &str, &str, &str, &str); 4] = [
    (
        "ORN2026000000001",
        "Örnek Kırtasiye",
        "9999936301",
        "100.00",
        "20.00",
    ),
    (
        "ORN2026000000002",
        "Deneme Nakliyat",
        "9999936301",
        "2500.00",
        "500.00",
    ),
    (
        "ORN2026000000003",
        "Örnek Kırtasiye",
        "9999936301",
        "80.00",
        "16.00",
    ),
    (
        "ORN2026000000004",
        "Numune Temizlik",
        "9999936301",
        "640.50",
        "128.10",
    ),
];
const PAYMENTS: [(&str, &str, &str); 4] = [
    ("ORN2026000000001", "120.00", "2026-07-10"),
    ("ORN2026000000002", "3000.00", "2026-07-11"),
    ("ORN2026000000003", "69.00", "2026-07-12"),
    ("ORN2026000000009", "45.00", "2026-07-13"),
];

fn invoice(one: &(&str, &str, &str, &str, &str)) -> Option<String> {
    let (number, seller, vkn, net, vat) = one;
    let total = dec(net)?.plus(dec(vat)?).ok()?;
    let all = [
        ("NUMBER", *number),
        ("SELLER", *seller),
        ("VKN", *vkn),
        ("NET", *net),
        ("VAT", *vat),
        ("ETTN", number.get(4..)?),
        ("TOTAL", &total.to_string()),
    ];
    Some(all.iter().fold(INVOICE.to_owned(), |text, (name, value)| {
        text.replace(&format!("@{name}@"), value)
    }))
}

fn dec(text: &str) -> Option<Dec> {
    Dec::from_outside(text).ok()
}

fn payments() -> Option<Vec<u8>> {
    let currency = Currency::parse("TRY").ok()?;
    let column = |field: &str, label: &str, kind| Column {
        field: field.to_owned(),
        label: label.to_owned(),
        others: Others::default(),
        kind,
        optional: false,
    };
    let columns = [
        column("no", "Invoice no", CellKind::Text),
        column("paid", "Paid", CellKind::Money(currency)),
        column("day", "Date", CellKind::Date),
    ];
    let rows: Option<Vec<Value>> = PAYMENTS
        .iter()
        .map(|(no, paid, day)| {
            let paid = Money::new(dec(paid)?, currency).ok()?;
            let fields = [
                ("no".to_owned(), Value::Text((*no).to_owned())),
                ("paid".to_owned(), Value::Money(paid)),
                ("day".to_owned(), Value::Date(Date::parse(day).ok()?)),
            ];
            Some(Value::Record(Record::new(fields).ok()?))
        })
        .collect();
    let sheet = Sheet {
        name: "Payments",
        columns: &columns,
        rows: &rows?,
    };
    write_workbook(&[sheet], Language::En).ok()
}

/// The names of the patterns.
pub(crate) fn names() -> Vec<&'static str> {
    patterns::ALL.iter().map(|one| one.name).collect()
}

/// The files of the example, or of a pattern. The program is not locked yet.
fn files(pattern: Option<&str>) -> Option<Vec<patterns::File>> {
    if let Some(name) = pattern {
        let pattern = patterns::ALL.iter().find(|one| one.name == name)?;
        let mut files = vec![
            ("README.md".to_owned(), pattern.readme.as_bytes().to_vec()),
            (format!("{name}.mdt"), pattern.program.as_bytes().to_vec()),
        ];
        files.extend((pattern.files)()?);
        return Some(files);
    }
    let mut files = vec![
        ("README.md".to_owned(), README.as_bytes().to_vec()),
        ("match-invoices.mdt".to_owned(), PROGRAM.as_bytes().to_vec()),
        ("payments.xlsx".to_owned(), payments()?),
    ];
    for one in &INVOICES {
        files.push((
            format!("invoices/{}.xml", one.0),
            invoice(one)?.into_bytes(),
        ));
    }
    Some(files)
}

/// Writes the example or a pattern into a new folder and gives the names of
/// its files.
pub(crate) fn make(
    home: &Home,
    local: &Local,
    folder: &Path,
    pattern: Option<&str>,
) -> Result<Vec<String>, Fail> {
    let failed = |e: std::io::Error| Fail::storage(folder.display(), &e);
    let broken = || Fail::new("example", "The example cannot be made.");
    if folder.exists() {
        return Err(Fail::new(
            "output_exists",
            format!("{} is there already. Name a new folder.", folder.display()),
        ));
    }
    let mut files = files(pattern).ok_or_else(broken)?;
    for (name, bytes) in &mut files {
        if name.ends_with(".mdt") {
            let text = String::from_utf8_lossy(bytes);
            *bytes = locked(home, local, &text, None)?.into_bytes();
        }
        let place = folder.join(name.as_str());
        std::fs::create_dir_all(place.parent().unwrap_or(folder)).map_err(failed)?;
    }
    std::fs::create_dir_all(folder.join("results")).map_err(failed)?;
    for (name, bytes) in &files {
        std::fs::write(folder.join(name), bytes).map_err(failed)?;
    }
    Ok(files.into_iter().map(|(name, _)| name).collect())
}
