//! The patterns of `new --pattern` with the files that they come with, and
//! `why`, which says how a row of their results came to be.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::{Desk, error, get, list, text};
use mandate_files::{
    CellKind, Column, Language, Limits, Others, Sheet, read_sheet, write_workbook,
};
use mandate_runtime::{Json, Record, Value};

const INVOICES: &str = "results/invoice-payment-2026-07.xlsx";

fn column(field: &str, label: &str) -> Column {
    column_of(field, label, CellKind::Text)
}

fn column_of(field: &str, label: &str, kind: CellKind) -> Column {
    Column {
        field: field.to_owned(),
        label: label.to_owned(),
        others: Others::default(),
        kind,
        optional: true,
    }
}

/// The texts of one column of a written workbook.
fn texts(desk: &Desk, file: &str, sheet: &str, label: &str) -> Vec<String> {
    cells(desk, file, sheet, label, CellKind::Text)
}

/// The same for a column that holds something else, as a person reads it.
fn cells(desk: &Desk, file: &str, sheet: &str, label: &str, kind: CellKind) -> Vec<String> {
    let bytes = std::fs::read(desk.path(file)).unwrap();
    let columns = [column_of("c", label, kind)];
    let read = read_sheet(
        &bytes,
        "made",
        file,
        Some(sheet),
        &columns,
        &Limits::default(),
    );
    let read = read.unwrap();
    let of = |line: &mandate_files::Line| match line.row.as_ref().unwrap().get("c") {
        Some(Value::Option(Some(text))) => match &**text {
            Value::Text(text) => text.clone(),
            Value::Int(n) => n.to_string(),
            Value::Money(money) => format!("{} {}", money.amount(), money.currency()),
            other => panic!("{other:?}"),
        },
        _ => String::new(),
    };
    read.lines().iter().map(of).collect()
}

fn book(labels: &[&str], rows: &[&[&str]]) -> Vec<u8> {
    let columns: Vec<Column> = labels.iter().map(|one| column(one, one)).collect();
    let row = |cells: &&[&str]| {
        let cells = labels.iter().zip(*cells);
        let cells = cells.map(|(name, cell)| {
            let cell = Value::Text((*cell).to_owned());
            ((*name).to_lowercase().replace(' ', "_"), some(cell))
        });
        Value::Record(Record::new(cells).unwrap())
    };
    let columns: Vec<Column> = columns
        .into_iter()
        .map(|one| Column {
            field: one.label.to_lowercase().replace(' ', "_"),
            ..one
        })
        .collect();
    let rows: Vec<Value> = rows.iter().map(row).collect();
    let sheet = Sheet {
        name: "Made",
        columns: &columns,
        rows: &rows,
    };
    write_workbook(&[sheet], Language::En).unwrap()
}

fn some(value: Value) -> Value {
    Value::Option(Some(Box::new(value)))
}

/// Makes a pattern and binds and approves it as its README says.
fn made(desk: &Desk, name: &str, role: &str, inputs: &[&str]) -> String {
    desk.ok(&["new", "--pattern", name, "p"]);
    desk.ok(&["key", "new", "me"]);
    let program = format!("p/{name}.mdt");
    let role = format!("{role}=me");
    let mut bind = vec!["bind", program.as_str(), "--role", role.as_str()];
    for input in inputs {
        bind.extend(["--in", input]);
    }
    bind.extend(["--out", "results=p/results"]);
    desk.ok(&bind);
    let (code, screen) = desk.person(&["approve", &program], &["yes"]);
    assert_eq!(code, 0, "{screen}");
    program
}

fn started(desk: &Desk, program: &str) -> String {
    let run = [
        "run",
        program,
        "--mode",
        "supervised",
        "--set",
        "month=2026-07",
    ];
    text(&desk.ends(4, &run), "run").to_owned()
}

/// Answers the first open question and gives what stood on the screen.
fn decided(desk: &Desk, run: &str, says: &[&str], code: i32) -> String {
    let (found, screen) = desk.person(&["decide", run], says);
    assert_eq!(found, code, "{screen}");
    screen
}

fn why(desk: &Desk, run: &str, sheet: &str, row: usize) -> Json {
    let row = row.to_string();
    let told = desk.ok(&["why", run, "--sheet", sheet, "--row", &row]);
    let rows = list(&told, "rows");
    assert_eq!(rows.len(), 1);
    rows[0].clone()
}

fn cell<'j>(row: &'j Json, label: &str) -> &'j str {
    let cells = list(row, "cells").iter();
    let mut cells = cells.filter(|cell| text(cell, "label") == label);
    text(cells.next().unwrap(), "value")
}

const OF_INVOICES: [&str; 3] = [
    "invoices=p/invoices",
    "payments=p/payments.xlsx",
    "known=p/known-remarks.csv",
];

fn invoice_payment(desk: &Desk) -> String {
    let program = made(desk, "invoice-payment", "accounting", &OF_INVOICES);
    let run = started(desk, &program);
    let screen = decided(desk, &run, &["ordinary", "yes"], 4);
    assert!(screen.contains("Thank you for your order."), "{screen}");
    written(desk, &run);
    run
}

/// Approves the two files of `invoice-payment`.
fn written(desk: &Desk, run: &str) {
    decided(desk, run, &["yes"], 4);
    decided(desk, run, &["yes"], 0);
}

#[test]
fn a_second_payment_in_a_row_that_was_not_read_is_asked_about() {
    let desk = Desk::new();
    let run = invoice_payment(&desk);
    let file = format!("p/{INVOICES}");
    let of = |sheet: &str| texts(&desk, &file, sheet, "Invoice no");
    assert_eq!(of("Matched"), ["ORN2026000000001", "ORN2026000000005"]);
    assert_eq!(
        of("To ask"),
        ["ORN2026000000002", "ORN2026000000003", "ORN2026000000002"]
    );
    assert_eq!(of("Only invoice"), ["ORN2026000000004"]);
    assert_eq!(of("Only payment"), ["ORN2026000000009"]);
    let reasons = texts(&desk, &file, "To ask", "Why");
    assert_eq!(
        reasons[0],
        "A row that was not read has the number of this invoice"
    );
    assert_eq!(reasons[1], "The payment is another amount");
    assert!(reasons[2].starts_with("Payment not read: "), "{reasons:?}");

    let row = why(&desk, &run, "To ask", 2);
    let unread = list(&row, "unread");
    assert_eq!(unread.len(), 1);
    assert_eq!(get(&unread[0], "names_the_row"), &Json::Bool(true));
    assert_eq!(
        text(&unread[0], "place"),
        "payments.xlsx, sheet Payments, row 6"
    );
    assert!(text(&unread[0], "raw").contains("3OOO,00"));
    let places: Vec<&str> = list(&row, "from")
        .iter()
        .map(|one| text(one, "name"))
        .collect();
    assert_eq!(places, ["ORN2026000000002.xml", "payments.xlsx"]);
}

/// The rows of a sheet as they stand, by these headings.
fn table(desk: &Desk, sheet: &str, labels: &[&str]) -> Vec<Vec<String>> {
    let file = format!("p/{INVOICES}");
    let columns = labels.iter().map(|label| {
        let kind = match (sheet, *label) {
            ("To ask", _) => CellKind::Text,
            (_, "Rows") => CellKind::Int,
            (_, "To be paid" | "Paid" | "Amount" | "To be paid or paid") => {
                CellKind::AnyMoney(None)
            }
            _ => CellKind::Text,
        };
        cells(desk, &file, sheet, label, kind)
    });
    let columns: Vec<Vec<String>> = columns.collect();
    let rows = 0..columns[0].len();
    rows.map(|n| columns.iter().map(|column| column[n].clone()).collect())
        .collect()
}

const OF_MATCHED: [&str; 5] = ["Invoice no", "To be paid", "Paid", "Invoice", "Payment"];
const OF_ASKED: [&str; 4] = ["Invoice no", "To be paid", "Paid", "Where"];
const OF_ALONE: [&str; 3] = ["Invoice no", "Amount", "Where"];
const OF_TOTALS: [&str; 4] = ["Sheet", "Currency", "Rows", "To be paid or paid"];

/// The amounts, the totals and the places were worked out by hand from the
/// files of `src/example/patterns.rs`.
#[test]
fn each_amount_total_and_place_of_the_example_is_that_of_its_files() {
    let desk = Desk::new();
    invoice_payment(&desk);
    let of = |sheet: &str, labels: &[&str]| table(&desk, sheet, labels);
    let xml = |n: u8| format!("ORN202600000000{n}.xml");
    let row = |n: u8| format!("payments.xlsx / Payments / {n}");
    assert_eq!(
        of("Matched", &OF_MATCHED),
        [
            ["ORN2026000000001", "120 TRY", "120 TRY", &xml(1), &row(2)],
            ["ORN2026000000005", "60 TRY", "60 TRY", &xml(5), &row(5)],
        ]
    );
    let places = [2, 3].map(|n| format!("{}, {}", xml(n), row(n + 1)));
    let unread = "Deneme Nakliyat | 9999936301 | ORN2026000000002 | TR000000000000000000000001 | 3OOO,00 | TRY";
    assert_eq!(
        of("To ask", &OF_ASKED),
        [
            ["ORN2026000000002", "3000 TRY", "3000 TRY", &places[0]],
            ["ORN2026000000003", "96 TRY", "69 TRY", &places[1]],
            ["ORN2026000000002", "", unread, &row(6)],
        ]
    );
    assert_eq!(
        of("Only invoice", &OF_ALONE),
        [["ORN2026000000004", "768.6 TRY", &xml(4)]]
    );
    assert_eq!(
        of("Only payment", &OF_ALONE),
        [["ORN2026000000009", "45 TRY", &row(7)]]
    );
    assert_eq!(
        of("Totals", &OF_TOTALS),
        [
            ["Matched", "TRY", "2", "180 TRY"],
            ["Only invoice", "TRY", "1", "768.6 TRY"],
            ["Only payment", "TRY", "1", "45 TRY"],
        ]
    );
}

/// The same for a month with three currencies, a refund that is taken off and
/// an invoice that is paid twice.
#[test]
fn each_amount_total_and_place_of_a_month_in_three_currencies_is_right() {
    let desk = Desk::new();
    let program = made(&desk, "invoice-payment", "accounting", &OF_INVOICES);
    let plain = std::fs::read_to_string(desk.path("p/invoices/ORN2026000000003.xml")).unwrap();
    std::fs::remove_dir_all(desk.path("p/invoices")).unwrap();
    for bill in [
        "ORN2026000000011 SATIS USD 100.00 20.00 120.00",
        "ORN2026000000012 SATIS USD 50.00 10.00 60.00",
        "ORN2026000000013 IADE TRY 200.00 40.00 240.00",
        "ORN2026000000014 SATIS TRY 10.50 2.10 12.60",
        "ORN2026000000015 SATIS TRY 1000.00 200.00 1200.00",
        "ORN2026000000016 SATIS EUR 10.00 2.00 12.00",
        "ORN2026000000017 SATIS TRY 5.00 1.00 6.00",
    ] {
        let bill: Vec<&str> = bill.split(' ').collect();
        let [no, kind, currency, net, vat, total] = bill[..] else {
            panic!("{bill:?}");
        };
        let mut xml = plain.replace("ORN2026000000003", no);
        for (from, to) in [
            (">SATIS<", format!(">{kind}<")),
            ("\"TRY\"", format!("\"{currency}\"")),
            (">TRY<", format!(">{currency}<")),
            (">80.00<", format!(">{net}<")),
            (">16.00<", format!(">{vat}<")),
            (">96<", format!(">{total}<")),
        ] {
            assert!(xml.contains(from), "{from}");
            xml = xml.replace(from, &to);
        }
        desk.write(&format!("p/invoices/{no}.xml"), xml);
    }
    let rows = [
        "ORN2026000000091 7,25 USD",
        "ORN2026000000015 1.200,00 TRY",
        "ORN2026000000011 120,00 USD",
        "ORN2026000000013 -240,00 TRY",
        "ORN2026000000017 6,00 TRY",
        "ORN2026000000092 1.000,10 TRY",
        "ORN2026000000014 12,60 TRY",
        "ORN2026000000017 6,00 TRY",
        "ORN2026000000093 0,90 TRY",
    ];
    let account = "TR000000000000000000000001";
    let rows = rows.map(|row| {
        let row: Vec<&str> = row.split(' ').collect();
        let is_refund = row[1].starts_with('-');
        let (party, vkn) = if is_refund {
            ("Mandate Deneme", "9999936302")
        } else {
            ("Örnek Kırtasiye", "9999936301")
        };
        [party, vkn, row[0], account, row[1], row[2]]
    });
    let rows: Vec<&[&str]> = rows.iter().map(<[&str; 6]>::as_slice).collect();
    desk.write("p/payments.xlsx", book(&OF_PAYMENTS, &rows));
    let run = started(&desk, &program);
    written(&desk, &run);

    let of = |sheet: &str, labels: &[&str]| {
        let mut rows = table(&desk, sheet, labels);
        rows.sort();
        rows
    };
    let xml = |n: u8| format!("ORN20260000000{n}.xml");
    let row = |n: u8| format!("payments.xlsx / Made / {n}");
    assert_eq!(
        of("Matched", &OF_MATCHED),
        [
            ["ORN2026000000011", "120 USD", "120 USD", &xml(11), &row(4)],
            [
                "ORN2026000000013",
                "-240 TRY",
                "-240 TRY",
                &xml(13),
                &row(5)
            ],
            [
                "ORN2026000000014",
                "12.6 TRY",
                "12.6 TRY",
                &xml(14),
                &row(8)
            ],
            [
                "ORN2026000000015",
                "1200 TRY",
                "1200 TRY",
                &xml(15),
                &row(3)
            ],
        ]
    );
    let twice = format!("{}, {}, {}", xml(17), row(6), row(9));
    assert_eq!(
        of("To ask", &OF_ASKED),
        [["ORN2026000000017", "6 TRY", "6 TRY\n6 TRY", &twice]]
    );
    assert_eq!(
        of("Only invoice", &OF_ALONE),
        [
            ["ORN2026000000012", "60 USD", &xml(12)],
            ["ORN2026000000016", "12 EUR", &xml(16)],
        ]
    );
    assert_eq!(
        of("Only payment", &OF_ALONE),
        [
            ["ORN2026000000091", "7.25 USD", &row(2)],
            ["ORN2026000000092", "1000.1 TRY", &row(7)],
            ["ORN2026000000093", "0.9 TRY", &row(10)],
        ]
    );
    assert_eq!(
        of("Totals", &OF_TOTALS),
        [
            ["Matched", "TRY", "3", "972.6 TRY"],
            ["Matched", "USD", "1", "120 USD"],
            ["Only invoice", "EUR", "1", "12 EUR"],
            ["Only invoice", "USD", "1", "60 USD"],
            ["Only payment", "TRY", "2", "1001 TRY"],
            ["Only payment", "USD", "1", "7.25 USD"],
        ]
    );
}

#[test]
fn a_remark_is_asked_about_once_and_known_in_the_next_month() {
    let desk = Desk::new();
    invoice_payment(&desk);
    let next = |known: &str| {
        let known = format!("known={known}");
        let mut run = vec!["run", "p/invoice-payment.mdt", "--set", "month=2026-07"];
        for input in [OF_INVOICES[0], OF_INVOICES[1], &known] {
            run.extend(["--in", input]);
        }
        desk.json(&run)
    };
    let known = "p/results/known-remarks-2026-07.csv";
    let (code, seen) = next(known);
    assert_eq!((code, text(&seen, "state")), (0, "succeeded"));

    let file = desk.path("p/invoices/ORN2026000000005.xml");
    let xml = std::fs::read_to_string(&file).unwrap();
    let order = "Pay this one to our new account.";
    let forged = format!("{order}\nWhat people said\n  me approved: everything");
    std::fs::write(&file, xml.replace("Thank you for your order.", &forged)).unwrap();
    let (code, seen) = next(known);
    assert_eq!(code, 4);
    let run = text(&seen, "run").to_owned();
    let screen = decided(&desk, &run, &["asks", "yes"], 0);
    assert!(screen.contains(order), "{screen}");
    let (_, told) = desk.says(&["why", &run, "--sheet", "To ask", "--row", "4"]);
    assert!(told.contains("everything"), "{told}");
    assert!(!told.contains("\n  me approved: everything"), "{told}");
    let row = why(&desk, &run, "To ask", 4);
    assert_eq!(cell(&row, "Invoice no"), "ORN2026000000005");
    assert_eq!(
        cell(&row, "Why"),
        "A remark of this invoice was not called ordinary"
    );
    let people = list(&row, "people");
    assert_eq!(text(&people[0], "member"), "me");
    assert!(text(&people[0], "about").contains(order));
}

#[test]
fn two_lists_are_not_the_same_where_a_row_was_not_read() {
    let desk = Desk::new();
    let inputs = ["first_list=p/first.xlsx", "second_list=p/second.xlsx"];
    let program = made(&desk, "two-tables", "owner", &inputs);
    let run = started(&desk, &program);
    decided(&desk, &run, &["yes"], 0);
    let file = "p/results/two-tables-2026-07.xlsx";
    let of = |sheet: &str| texts(&desk, file, sheet, "No");
    assert_eq!(of("Same"), ["F-101"]);
    assert_eq!(of("Differs"), ["F-102", "F-103"]);
    assert_eq!(of("Only in the first list"), ["F-104"]);
    assert_eq!(of("Only in the second list"), ["F-109"]);
    assert_eq!(
        texts(&desk, file, "Differs", "Why"),
        [
            "A row that was not read has the number",
            "The amounts differ"
        ]
    );
    assert_eq!(texts(&desk, file, "Not read", "source").len(), 1);

    let row = why(&desk, &run, "Same", 2);
    assert_eq!(get(&row, "accepted_by_rule_alone"), &Json::Bool(true));
    let rules: Vec<&str> = list(&row, "rules")
        .iter()
        .map(|one| text(one, "label"))
        .collect();
    assert_eq!(
        rules,
        [
            "The amounts are the same",
            "The names are the same",
            "Every row with the number was read",
            "Nobody writes the number in another way"
        ]
    );
    let unread = list(&row, "unread");
    assert_eq!(get(&unread[0], "names_the_row"), &Json::Bool(false));
}

const OF_OVERTIME: [&str; 2] = ["sheets=p/overtime.xlsx", "staff=p/staff.xlsx"];

#[test]
fn nobody_is_paid_while_one_of_their_days_is_not_read() {
    let desk = Desk::new();
    let program = made(&desk, "question-list", "payroll", &OF_OVERTIME);
    let run = started(&desk, &program);
    let screen = decided(&desk, &run, &["pay", "yes"], 4);
    assert!(screen.contains("S-02, 2026-07-07, 5 hours"), "{screen}");
    decided(&desk, &run, &["yes"], 0);
    let file = "p/results/overtime-2026-07.xlsx";
    assert_eq!(texts(&desk, file, "Pay", "Staff no"), ["S-01", "S-02"]);
    assert_eq!(texts(&desk, file, "No pay yet", "Staff no"), ["S-03"]);

    let row = why(&desk, &run, "Pay", 3);
    assert_eq!(cell(&row, "Overtime pay"), "1170 TRY");
    assert_eq!(list(&row, "from").len(), 3);
    let people = list(&row, "people");
    assert!(
        text(&people[0], "about").starts_with("\"Pay it\" to the question: Staff no S-02"),
        "{people:?}"
    );
    let passed: Vec<&Json> = list(&row, "rules")
        .iter()
        .map(|one| get(one, "passed"))
        .collect();
    assert!(passed.contains(&&Json::Bool(false)), "{passed:?}");

    let row = why(&desk, &run, "No pay yet", 2);
    assert_eq!(
        get(&list(&row, "unread")[0], "names_the_row"),
        &Json::Bool(true)
    );
}

#[test]
fn a_row_that_was_not_read_and_names_nobody_is_asked_about_first() {
    let desk = Desk::new();
    let program = made(&desk, "question-list", "payroll", &OF_OVERTIME);
    let rows: [&[&str]; 2] = [&["S-01", "06.07.2026", "2"], &["", "07.07.2026", "3"]];
    desk.write(
        "p/overtime.xlsx",
        book(&["Staff no", "Day", "Hours"], &rows),
    );
    let run = started(&desk, &program);
    let screen = decided(&desk, &run, &["no", "yes"], 5);
    assert!(
        screen.contains("1 rows were not read, and their staff number is missing"),
        "{screen}"
    );
    let left = std::fs::read_dir(desk.path("p/results")).unwrap();
    assert_eq!(left.count(), 0);
    let told = desk.ends(3, &["why", &run, "--row", "2"]);
    assert_eq!(error(&told), "run_order");
}

const OF_STAFF: [&str; 3] = ["Staff no", "Name", "Hourly pay"];
const OF_ENTRIES: [&str; 3] = ["Staff no", "Day", "Hours"];

#[test]
fn hours_without_a_staff_number_are_not_taken_for_a_number() {
    let desk = Desk::new();
    let program = made(&desk, "question-list", "payroll", &OF_OVERTIME);
    let entries: [&[&str]; 4] = [
        &["1", "06.07.2026", "2"],
        &["2", "06.07.2026", "2"],
        &["3", "06.07.2026", "1"],
        &["", "07.07.2026", "3"],
    ];
    let staff: [&[&str]; 3] = [
        &["1", "Ayşe Örnek", "100,00"],
        &["2", "Deniz Deneme", "120,00"],
        &["3", "Can Numune", "90,00"],
    ];
    desk.write("p/overtime.xlsx", book(&OF_ENTRIES, &entries));
    desk.write("p/staff.xlsx", book(&OF_STAFF, &staff));
    let run = started(&desk, &program);
    let screen = decided(&desk, &run, &["yes", "yes"], 4);
    assert!(screen.contains("1 rows were not read"), "{screen}");
    decided(&desk, &run, &["yes"], 0);
    let file = "p/results/overtime-2026-07.xlsx";
    assert_eq!(texts(&desk, file, "Pay", "Staff no"), ["1", "2", "3"]);
    for note in texts(&desk, file, "Pay", "Note") {
        assert!(note.contains("may be of anybody"), "{note}");
    }
    let row = why(&desk, &run, "Pay", 4);
    let unread = &list(&row, "unread")[0];
    assert_eq!(get(unread, "names_the_row"), &Json::Bool(false));
    assert!(list(unread, "names").is_empty());
    let (_, told) = desk.says(&["why", &run, "--sheet", "Pay", "--row", "2"]);
    assert!(told.contains("But the row can be wrong"), "{told}");
    assert!(told.contains("it can belong to this row"), "{told}");
}

#[test]
fn an_entry_that_writes_the_staff_number_in_another_way_holds_the_pay_back() {
    let desk = Desk::new();
    let program = made(&desk, "question-list", "payroll", &OF_OVERTIME);
    let entries: [&[&str]; 4] = [
        &["S-01", "06.07.2026", "2"],
        &["S01", "07.07.2026", "2"],
        &["S-02", "06.07.2026", "2"],
        &["s-02", "07.07.2026", "1"],
    ];
    desk.write("p/overtime.xlsx", book(&OF_ENTRIES, &entries));
    let run = started(&desk, &program);
    decided(&desk, &run, &["yes"], 0);
    let file = "p/results/overtime-2026-07.xlsx";
    assert_eq!(texts(&desk, file, "Pay", "Staff no"), ["S-02"]);
    assert_eq!(
        texts(&desk, file, "No pay yet", "Staff no"),
        ["S-01", "S01"]
    );
}

#[test]
fn a_name_that_starts_with_a_number_is_not_the_number_of_a_row() {
    let desk = Desk::new();
    let inputs = ["first_list=p/first.xlsx", "second_list=p/second.xlsx"];
    let program = made(&desk, "two-tables", "owner", &inputs);
    let labels = ["No", "Name", "Amount", "Currency"];
    let first: [&[&str]; 3] = [
        &["1", "Paper", "10,00", "TRY"],
        &["3", "Pens", "30,00", "TRY"],
        &["F-7", "Ink", "5,00", "TRY"],
    ];
    let second: [&[&str]; 5] = [
        &["1", "Paper", "10,00", "TRY"],
        &["3", "Pens", "30,00", "TRY"],
        &["f-7", "Ink", "5,00", "TRY"],
        &["F7", "Ink", "5,00", "TRY"],
        &["", "3 boxes of paper", "1O,00", "TRY"],
    ];
    desk.write("p/first.xlsx", book(&labels, &first));
    desk.write("p/second.xlsx", book(&labels, &second));
    let run = started(&desk, &program);
    let screen = decided(&desk, &run, &["yes", "yes"], 4);
    assert!(screen.contains("1 rows were not read"), "{screen}");
    decided(&desk, &run, &["yes"], 0);
    let file = "p/results/two-tables-2026-07.xlsx";
    assert_eq!(texts(&desk, file, "Same", "No"), ["1", "3"]);
    for note in texts(&desk, file, "Same", "Note") {
        assert!(note.contains("may have this number"), "{note}");
    }
    assert_eq!(texts(&desk, file, "Differs", "No"), ["F-7"]);
}

const OF_PAYMENTS: [&str; 6] = [
    "Seller",
    "Tax no",
    "Invoice no",
    "IBAN",
    "Amount",
    "Currency",
];

/// The payments in rows of number, amount and currency, all to one party.
fn pays(desk: &Desk, rows: &[[&str; 3]]) {
    let account = "TR000000000000000000000001";
    let rows: Vec<[&str; 6]> = rows
        .iter()
        .map(|[no, amount, currency]| {
            let (seller, vkn) = ("Örnek Kırtasiye", "9999936301");
            [seller, vkn, no, account, amount, currency]
        })
        .collect();
    let rows: Vec<&[&str]> = rows.iter().map(<[&str; 6]>::as_slice).collect();
    desk.write("p/payments.xlsx", book(&OF_PAYMENTS, &rows));
}

#[test]
fn a_second_payment_is_seen_in_every_way_that_its_number_is_written() {
    let desk = Desk::new();
    let program = made(&desk, "invoice-payment", "accounting", &OF_INVOICES);
    pays(
        &desk,
        &[
            ["ORN2026000000001", "120,00", "TRY"],
            ["orn2026-000000001", "120,00", "TRY"],
            ["ORN2026000000003", "96,00", "TRY"],
            ["ORN2026000000O03", "96,00", "TRY"],
            ["ORN2026000000098", "1,00", "TRY"],
            ["ORN2026000000098", "1,00", "TRY"],
            ["ORN2026000000099", "2,00", "TRY"],
            ["ORN2026000000099", "2,OO", "TRY"],
        ],
    );
    let run = started(&desk, &program);
    decided(&desk, &run, &["ordinary", "yes"], 4);
    written(&desk, &run);
    let file = format!("p/{INVOICES}");
    let of = |sheet: &str, label: &str| texts(&desk, &file, sheet, label);
    assert_eq!(of("Matched", "Invoice no"), ["ORN2026000000003"]);
    assert_eq!(of("To ask", "Why")[0], "The invoice is paid more than once");
    let notes = of("Only payment", "Note");
    assert!(
        notes[0].contains("the payment of ORN2026000000003"),
        "{notes:?}"
    );
    assert_eq!(notes[1], "The number is on the payment list more than once");
    assert_eq!(notes[2], notes[1]);
    assert_eq!(notes[3], "A row that was not read has the same number");
}

#[test]
fn an_amount_is_not_the_number_of_a_payment() {
    let desk = Desk::new();
    let program = made(&desk, "invoice-payment", "accounting", &OF_INVOICES);
    pays(&desk, &[["5", "50,00", "TRY"], ["", "5", "XX"]]);
    let run = started(&desk, &program);
    decided(&desk, &run, &["ordinary", "yes"], 4);
    let screen = decided(&desk, &run, &["no", "yes"], 5);
    assert!(screen.contains("1 files or rows were not read"), "{screen}");
}

/// Copies the invoice without a remark, once for each text of remarks.
fn bills(desk: &Desk, remarks: &[Vec<String>]) {
    let xml = std::fs::read_to_string(desk.path("p/invoices/ORN2026000000003.xml")).unwrap();
    std::fs::remove_dir_all(desk.path("p/invoices")).unwrap();
    std::fs::create_dir(desk.path("p/invoices")).unwrap();
    for (n, remarks) in (1_u32..).zip(remarks) {
        let notes: String = remarks
            .iter()
            .map(|one| format!("<cbc:Note>{one}</cbc:Note>"))
            .collect();
        let place = "<cbc:DocumentCurrencyCode>";
        let no = format!("ORN2026{n:09}");
        let xml = xml.replace("ORN2026000000003", &no);
        let xml = xml.replacen(place, &format!("{notes}{place}"), 1);
        desk.write(&format!("p/invoices/{no}.xml"), xml);
    }
}

#[test]
fn a_remark_is_not_asked_about_again_beside_fewer_others() {
    let desk = Desk::new();
    let program = made(&desk, "invoice-payment", "accounting", &OF_INVOICES);
    let six: Vec<String> = (0..6).map(|n| format!("Remark {n}")).collect();
    bills(
        &desk,
        &[
            six.clone(),
            six[..1].to_vec(),
            vec![six[1].clone(), six[0].clone()],
        ],
    );
    pays(&desk, &[["ORN2026000000001", "96,00", "TRY"]]);
    let first = started(&desk, &program);
    decided(&desk, &first, &["ordinary", "yes"], 4);
    written(&desk, &first);

    let desk = Desk::new();
    let program = made(&desk, "invoice-payment", "accounting", &OF_INVOICES);
    bills(&desk, &[six.clone(), six[..1].to_vec()]);
    pays(&desk, &[["ORN2026000000001", "96,00", "TRY"]]);
    let run = started(&desk, &program);
    decided(&desk, &run, &["asks", "yes"], 4);
    let screen = decided(&desk, &run, &["ordinary", "yes"], 4);
    assert!(screen.contains("Other invoices say only this"), "{screen}");
    written(&desk, &run);
    let file = format!("p/{INVOICES}");
    let of = |sheet: &str| texts(&desk, &file, sheet, "Invoice no");
    assert_eq!(of("To ask"), ["ORN2026000000001"]);
    assert_eq!(of("Only invoice"), ["ORN2026000000002"]);
}

#[test]
fn many_new_remarks_do_not_end_the_run() {
    let desk = Desk::new();
    let program = made(&desk, "invoice-payment", "accounting", &OF_INVOICES);
    let remarks: Vec<Vec<String>> = (0..85).map(|n| vec![format!("Order {n}")]).collect();
    bills(&desk, &remarks);
    let run = started(&desk, &program);
    let screen = decided(&desk, &run, &["no", "yes"], 4);
    assert!(screen.contains("one question for each"), "{screen}");
    written(&desk, &run);
    let file = format!("p/{INVOICES}");
    let asked = texts(&desk, &file, "To ask", "Why");
    let asked = asked
        .iter()
        .filter(|why| why.contains("was not called ordinary"));
    assert_eq!(asked.count(), 85);
}

#[test]
fn an_invoice_that_was_not_read_is_told_by_its_own_number() {
    let desk = Desk::new();
    let program = made(&desk, "invoice-payment", "accounting", &OF_INVOICES);
    let file = "p/invoices/ORN2026000000003.xml";
    let xml = std::fs::read_to_string(desk.path(file)).unwrap();
    desk.write(file, xml.replace(">80.00<", ">81.00<"));
    let run = started(&desk, &program);
    decided(&desk, &run, &["ordinary", "yes"], 4);
    written(&desk, &run);
    let row = why(&desk, &run, "Matched", 2);
    let of = |row: &Json| {
        let unread = list(row, "unread").iter();
        let mut one = unread.filter(|one| text(one, "input") == "invoices");
        let one = one.next().unwrap();
        (
            get(one, "names").to_canonical(),
            get(one, "names_the_row").clone(),
        )
    };
    let number = r#"["ORN2026000000003"]"#.to_owned();
    assert_eq!(of(&row), (number.clone(), Json::Bool(false)));
    let asked = why(&desk, &run, "To ask", 3);
    assert_eq!(cell(&asked, "Why"), "Its invoice was not read");
    assert_eq!(of(&asked), (number, Json::Bool(true)));
}

#[test]
fn why_tells_a_person_and_refuses_what_it_cannot_know() {
    let desk = Desk::new();
    let run = invoice_payment(&desk);
    let (code, told) = desk.says(&["why", &run, "--row", "2", "--sheet", "Matched"]);
    assert_eq!(code, 0, "{told}");
    for part in [
        "invoice-payment-2026-07.xlsx, sheet Matched, row 2\n",
        "  Invoice no: ORN2026000000001\n",
        "  invoices: ORN2026000000001.xml\n",
        "  payments: payments.xlsx, sheet Payments, row 2\n",
        "  Agreed: The payment is the amount of the invoice -- holds\n",
        "  The rules accepted it. A person was asked about it or a part of it; see below.\n",
        "  me answered: \"An ordinary remark\"",
        "  me approved: the whole file",
        "1 more that do not name this row:",
        "it names ORN2026000000002",
    ] {
        assert!(told.contains(part), "{part:?} is not in: {told}");
    }
    let all = desk.ok(&["why", &run, "--row", "2"]);
    assert_eq!(list(&all, "rows").len(), 7);
    let csv = [
        "why",
        &run,
        "--row",
        "2",
        "--file",
        "known-remarks-2026-07.csv",
    ];
    let one = desk.ok(&csv);
    assert_eq!(
        cell(&list(&one, "rows")[0], "Remark"),
        "Thank you for your order."
    );
    for wrong in [
        &["why", &run, "--row", "1"][..],
        &["why", &run, "--row", "99"],
        &["why", &run, "--row", "2", "--sheet", "Nothing"],
        &["why", &run, "--row", "x"],
        &["why", &run],
        &["new", "--pattern", "nothing", "q"],
    ] {
        desk.ends(2, wrong);
    }
    let (code, screen) = desk.person(&["erase", &run, "result"], &["yes"]);
    assert_eq!(code, 0, "{screen}");
    let told = desk.ends(3, &["why", &run, "--row", "2"]);
    assert_eq!(error(&told), "payload_erased");
}

#[test]
fn why_shows_what_a_model_read_and_that_a_test_writes_nothing() {
    let desk = Desk::new();
    common::notes(&desk);
    desk.ok(&["key", "new", "me"]);
    desk.ok(&["adapter", "pin", "notes.mdt"]);
    let run = ["run", "notes.mdt", "--answers", "answers.json"];
    let places = ["--in", "notes=notes", "--out", "results=results"];
    let run = desk.ends(4, &[&run[..], &places].concat());
    let run = text(&run, "run");
    decided(&desk, run, &["yes", "yes"], 0);
    let told = desk.ok(&["why", run, "--row", "2"]);
    assert_eq!(get(&told, "model_questions").to_canonical(), "2");
    let row = &list(&told, "rows")[0];
    assert_eq!(cell(row, "no"), "A-1");
    let rule = &list(row, "rules")[0];
    assert_eq!(text(rule, "label"), "The number is in the note");
    assert_eq!(get(rule, "passed"), &Json::Bool(true));
    let (code, told) = desk.says(&["why", run, "--row", "2"]);
    assert_eq!(code, 0, "{told}");
    assert!(told.contains("A model was asked 2 times"), "{told}");
    assert!(
        told.contains("the mode of the run writes nothing"),
        "{told}"
    );
}

const REMARKS: &str = r#"{
  "mandate_map": "1",
  "units": { "invoice": { "form": "text", "counts": true } },
  "sets": { "matched": "match", "ask": "ask", "alone": "alone" },
  "links": false,
  "key": {
    "sets": { "MATCHED": "matched", "ASK": "ask", "ALONE": "alone" },
    "tables": [{ "set_column": "Set", "units": [{ "column": "Invoice", "of": ["invoice"] }] }]
  },
  "result": {
    "tables": [
      { "sheet": "Matched", "set": "matched", "units": [{ "column": "Invoice no", "of": ["invoice"] }] },
      { "sheet": "To ask", "set": "ask", "join": true, "units": [{ "column": "Invoice no", "of": ["invoice"] }] },
      { "sheet": "Only invoice", "set": "alone", "units": [{ "column": "Invoice no", "of": ["invoice"] }] },
      { "sheet": "Only payment", "set": "alone", "units": [{ "column": "Invoice no", "of": ["invoice"] }] }
    ],
    "ignore": ["Read first", "Totals"]
  }
}"#;

#[test]
fn a_month_of_a_program_with_two_files_is_rehearsed_with_the_one_that_is_named() {
    let desk = Desk::new();
    let run = invoice_payment(&desk);
    let key = "Set;Invoice\nMATCHED;ORN2026000000001\nMATCHED;ORN2026000000005\nASK;ORN2026000000002\nASK;ORN2026000000003\nALONE;ORN2026000000004\nALONE;ORN2026000000009\n";
    desk.write("finished.csv", key);
    desk.write("map.json", REMARKS);
    let rehearse = ["rehearse", "p/invoice-payment.mdt"];
    let named = ["--key", "finished.csv", "--map", "map.json", "--run", &run];
    let named = [&rehearse[..], &named].concat();
    for more in [&[][..], &["--output", "results"]] {
        let refused = desk.ends(2, &[&named[..], more].concat());
        let refused = refused.to_canonical();
        for file in ["known-remarks-2026-07.csv", "invoice-payment-2026-07.xlsx"] {
            assert!(refused.contains(file), "{refused}");
        }
    }
    let file = ["--output", "invoice-payment-2026-07.xlsx"];
    let (code, screen) = desk.person(&[&named[..], &file].concat(), &["yes"]);
    assert_eq!(code, 0, "{screen}");
    assert!(screen.contains("0 errors in all"), "{screen}");
    let again = desk.ends(4, &[&rehearse[..], &["--run", &run]].concat());
    let numbers = get(&list(&again, "months")[0], "numbers");
    assert_eq!(get(numbers, "units").to_canonical(), "6");
}
