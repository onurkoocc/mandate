//! Which library owns which function (IR-24).

/// Each library with its functions, both sorted.
pub const LIBRARIES: [(&str, &[&str]); 6] = [
    ("adapters.csv", &["read_csv", "write_new_csv"]),
    ("adapters.efatura", &["read_efatura"]),
    (
        "adapters.excel",
        &["read_sheet", "sheet", "write_new_workbook"],
    ),
    ("adapters.text", &["read_text_folder"]),
    (
        "adapters.tr_checks",
        &["valid_iban", "valid_tckn", "valid_vkn"],
    ),
    (
        "std.table",
        &[
            "all",
            "any",
            "ask_each",
            "check",
            "desc",
            "filter",
            "first",
            "group",
            "infer_each",
            "match_exact",
            "max",
            "min",
            "select",
            "sort",
            "sum",
            "unique",
        ],
    ),
];

/// The library that owns `function`, or `None` for one that needs no `use`
/// or does not exist.
#[must_use]
pub fn owner(function: &str) -> Option<&'static str> {
    LIBRARIES
        .iter()
        .find(|(_, functions)| functions.contains(&function))
        .map(|(library, _)| *library)
}

/// Whether `function` writes a file (IR-61).
#[must_use]
pub fn writes(function: &str) -> bool {
    matches!(function, "write_new_csv" | "write_new_workbook")
}
