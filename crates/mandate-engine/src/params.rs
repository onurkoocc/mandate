//! The parameters of a write as the ledger keeps them. A row that an adapter
//! gets has the labels of its columns as names, and a stored value has only
//! names of fields, so a stored row is a list in the order of the columns.

use mandate_card::{Shown, Sight};
use mandate_runtime::{Json, Value};

use crate::json::{as_text, get, list, members, text};

fn each_table(params: &Json, change: impl Fn(&Json) -> Json + Copy) -> Json {
    let Json::Object(all) = params else {
        return params.clone();
    };
    let mut all = all.clone();
    if let Some(Json::List(sheets)) = all.get_mut("sheets") {
        for sheet in sheets {
            *sheet = each_table(sheet, change);
        }
    }
    if all.contains_key("columns") && all.contains_key("rows") {
        all.insert("rows".to_owned(), change(params));
    }
    Json::Object(all)
}

/// The parameters as they are stored.
pub(crate) fn pack(params: &Json) -> Json {
    each_table(params, |table| {
        let columns = list(get(table, "columns"));
        let rows = list(get(table, "rows")).iter().map(|row| {
            let cells = columns.iter().map(|c| get(row, text(c, "name")).clone());
            Json::List(cells.collect())
        });
        Json::List(rows.collect())
    })
}

/// The parameters as an adapter gets them.
pub(crate) fn unpack(params: &Json) -> Json {
    each_table(params, |table| {
        let columns = list(get(table, "columns"));
        let rows = list(get(table, "rows")).iter().map(|row| {
            let cells = columns.iter().zip(list(row));
            let cells = cells.map(|(c, cell)| (text(c, "name").to_owned(), cell.clone()));
            Json::Object(cells.collect())
        });
        Json::List(rows.collect())
    })
}

/// What a person sees of stored parameters.
pub(crate) fn shown(params: &Json) -> Vec<Shown> {
    let one = |label: &str, table: &Json| {
        let columns = list(get(table, "columns"));
        let rows = list(get(table, "rows")).iter().map(|row| {
            let cells = columns.iter().zip(list(row));
            let cells = cells.map(|(column, cell)| Shown {
                label: text(column, "name").to_owned(),
                value: sight(cell, as_text(get(column, "currency"))),
            });
            Sight::Fields(cells.collect())
        });
        Shown {
            label: label.to_owned(),
            value: Sight::List(rows.collect()),
        }
    };
    if members(params).any(|(name, _)| name == "sheets") {
        let sheets = list(get(params, "sheets")).iter();
        return sheets
            .map(|sheet| one(text(sheet, "name"), sheet))
            .collect();
    }
    vec![one(text(params, "name"), params)]
}

fn sight(cell: &Json, currency: Option<&str>) -> Sight {
    match (cell, currency) {
        (Json::Null, _) => Sight::Nothing,
        (Json::Text(amount), Some(currency)) => {
            Sight::Plain(Value::Text(format!("{amount} {currency}")))
        }
        _ => Value::from_json(cell).map_or(Sight::Nothing, Sight::Plain),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn stored_parameters_have_no_label_as_a_name_and_come_back_whole() {
        for params in [
            r#"{"columns":[{"name":"Invoice No","type":"text"},{"currency":"TRY","name":"$dec","type":"money"}],"name":"a.csv","output":"out","rows":[{"$dec":"1.5","Invoice No":"A-1"},{"$dec":null,"Invoice No":"A-2"}]}"#,
            r#"{"name":"a.xlsx","output":"out","sheets":[{"columns":[{"name":"No","type":"int"}],"name":"One","rows":[{"No":1}]},{"columns":[],"name":"Two","rows":[{}]}]}"#,
        ] {
            let params = Json::read(params.as_bytes()).unwrap();
            let stored = pack(&params);
            assert!(Value::from_json(&stored).is_ok());
            assert_eq!(unpack(&stored), params);
        }
    }
}
