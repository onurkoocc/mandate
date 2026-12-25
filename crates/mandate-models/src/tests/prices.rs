use mandate_lang::tariff::{SourceKind, Tariff};
use mandate_runtime::{Currency, Date, Dec, Int};

use super::*;
use crate::Profile;
use crate::tariff::{Missing, Rate, Table};

fn day(text: &str) -> Date {
    Date::parse(text).unwrap()
}

fn dec(text: &str) -> Dec {
    Dec::parse(text).unwrap()
}

fn package() -> Table {
    Table::of_package().unwrap()
}

fn currency(code: &str) -> Currency {
    Currency::parse(code).unwrap()
}

fn rate() -> Rate {
    Rate::by_hand(dec("51.5072"), day("2026-12-24"), "2026/243").unwrap()
}

fn tariff(provider: &str, code: &str, on: &str, rate: Option<&Rate>) -> Result<Tariff, Missing> {
    let found = package().tariff(&bound(provider), currency(code), day(on), rate)?;
    Ok(Tariff::read(&found).unwrap())
}

#[test]
fn every_model_of_a_profile_has_a_price() {
    assert_eq!(Profile::all().len(), 9);
    let table = package();
    for profile in Profile::all() {
        for offer in profile.models.iter().filter(|offer| offer.name != "*") {
            let url = profile.endpoints[0].url.replace('*', "made-up");
            let binding = bound_to(&profile.provider, &url, &offer.name, "null");
            for on in ["2026-12-25", "2027-01-01"] {
                let found = table.tariff(&binding, currency("USD"), day(on), None);
                let tariff = Tariff::read(&found.unwrap()).unwrap();
                assert_eq!(
                    (&tariff.provider, &tariff.model),
                    (&profile.provider, &offer.name)
                );
                assert_eq!(tariff.source, SourceKind::Table);
                assert_eq!(tariff.as_of, "2026-12-25T00:00:00.000Z");
                assert!(tariff.source_ref.contains("https://"));
            }
        }
    }
}

#[test]
fn a_price_in_lira_has_the_rate_and_the_margin() {
    let tariff = tariff("anthropic", "TRY", "2026-12-25", Some(&rate())).unwrap();
    let band = tariff.bands[0];
    assert_eq!(band.input, dec("216.33024"));
    assert_eq!(band.output, dec("1081.6512"));
    assert_eq!(band.cache_read, dec("10.816512"));
    assert_eq!(band.cache_write, dec("270.4128"));
    for part in ["2026/243", "2026-12-24", "51.5072", "5%"] {
        assert!(tariff.source_ref.contains(part), "{}", tariff.source_ref);
    }
}

#[test]
fn a_rate_is_needed_for_lira_alone_and_is_at_most_seven_days_old() {
    let of = |code: &str, on: &str, rate: Option<&Rate>| tariff("openai", code, on, rate).err();
    let rate = rate();
    assert_eq!(of("USD", "2026-12-25", None), None);
    assert_eq!(of("TRY", "2026-12-25", None), Some(Missing::Rate));
    assert_eq!(
        of("EUR", "2026-12-25", Some(&rate)),
        Some(Missing::Currency)
    );
    assert_eq!(of("TRY", "2026-12-31", Some(&rate)), None);
    assert_eq!(of("TRY", "2027-01-01", Some(&rate)), Some(Missing::RateOld));
    assert_eq!(of("TRY", "2026-12-23", Some(&rate)), Some(Missing::RateOld));
    for wrong in ["0", "-51.5"] {
        assert_eq!(Rate::by_hand(dec(wrong), day("2026-12-24"), "x"), None);
    }
}

#[test]
fn the_higher_price_counts_when_a_change_is_known() {
    for on in ["2026-12-25", "2026-12-31", "2027-01-01"] {
        let tariff = tariff("gemini", "USD", on, None).unwrap();
        let band = tariff.bands[0];
        assert_eq!((band.input, band.output), (dec("1.5"), dec("7.5")), "{on}");
        assert_eq!(band.cache_read, dec("0.15"));
        let is_said = tariff.source_ref.contains("changes on 2027-01-01");
        assert_eq!(is_said, on < "2027-01-01", "{}", tariff.source_ref);
    }
}

#[test]
fn a_change_keeps_the_higher_price_of_each_minute() {
    let band = |from: u64, to: u64, input: u64| {
        format!(
            r#"{{"from":{from},"to":{to},"input":"{input}","output":"1","cache_read":"1","cache_write":"1"}}"#
        )
    };
    let price = |from: &str, until: &str, bands: &str| {
        format!(
            r#"{{"provider":"openai","model":"gpt-6.2-sol","from":{from},"until":{until},"source":"x","bands":[{bands}]}}"#
        )
    };
    let now = price(
        "null",
        "\"2026-12-31\"",
        &format!("{},{}", band(0, 60, 5), band(60, 1440, 2)),
    );
    let next = price(
        "\"2027-01-01\"",
        "null",
        &format!("{},{}", band(0, 90, 3), band(90, 1440, 1)),
    );
    let table = format!(r#"{{"read":"2026-12-25","currency":"USD","prices":[{now},{next}]}}"#);
    let table = Table::read(table.as_bytes()).unwrap();
    let bands = |on: &str| {
        let found = table.tariff(&bound("openai"), currency("USD"), day(on), None);
        let bands = Tariff::read(&found.unwrap()).unwrap().bands;
        let bands = bands.iter().map(|b| (b.from, b.to, b.input));
        bands.collect::<Vec<_>>()
    };
    let wanted = [(0, 60, dec("5")), (60, 90, dec("3")), (90, 1440, dec("2"))];
    assert_eq!(bands("2026-12-31"), wanted);
    assert_eq!(
        bands("2027-01-01"),
        [(0, 90, dec("3")), (90, 1440, dec("1"))]
    );
}

#[test]
fn a_region_costs_its_part_more() {
    let url = "https://eu.api.openai.com/v1";
    let binding = bound_to("openai", url, "gpt-6.2-sol", "null");
    let table = package();
    let found = table.tariff(&binding, currency("USD"), day("2026-12-25"), None);
    let band = Tariff::read(&found.unwrap()).unwrap().bands[0];
    assert_eq!((band.input, band.output), (dec("2.2"), dec("11")));
    assert_eq!(
        (band.cache_read, band.cache_write),
        (dec("0.11"), dec("2.75"))
    );
}

#[test]
fn the_busy_hours_have_their_own_price() {
    let tariff = tariff("deepseek", "USD", "2026-12-25", None).unwrap();
    let bands = tariff.bands.iter();
    let bands: Vec<_> = bands.map(|b| (b.from, b.to, b.input)).collect();
    let (low, high) = (dec("0.15"), dec("0.3"));
    let wanted = [
        (0, 60, low),
        (60, 240, high),
        (240, 360, low),
        (360, 600, high),
        (600, 1440, low),
    ];
    assert_eq!(bands, wanted);
}

#[test]
fn a_model_of_this_computer_costs_nothing_in_any_currency() {
    for provider in ["ollama", "lmstudio"] {
        for code in ["TRY", "USD", "EUR"] {
            let tariff = tariff(provider, code, "2026-12-25", None).unwrap();
            let is_here = tariff.source_ref == "It runs on this computer.";
            assert_eq!(is_here, provider == "ollama", "{}", tariff.source_ref);
            let most = tariff.reserve(Int::new(9000).unwrap(), Int::new(9000).unwrap());
            assert_eq!(most, Ok(0));
        }
    }
}

#[test]
fn what_has_no_price_is_said() {
    let binding = bound_to("openai", "https://api.openai.com/v1", "gpt-made-up", "null");
    let table = package();
    let on = day("2026-12-25");
    let found = table.tariff(&binding, currency("USD"), on, None);
    assert_eq!(found, Err(Missing::Price));
    let found = table.tariff(&json("{}"), currency("USD"), on, None);
    assert_eq!(found, Err(Missing::Price));
}

#[test]
fn a_table_is_old_after_forty_five_days() {
    let table = package();
    assert_eq!(table.read_on(), day("2026-12-25"));
    assert!(!table.is_old(day("2027-02-08")));
    assert!(table.is_old(day("2027-02-09")));
}

#[test]
fn a_table_with_an_unknown_field_is_refused_by_its_name() {
    let table = include_str!("../../profiles/prices.json");
    for (from, to, said) in [
        (
            "\"from\": null",
            "\"made_up\": 1, \"from\": null",
            "made_up",
        ),
        ("\"read\"", "\"made_up\": 1, \"read\"", "made_up"),
        ("\"input\": \"4\"", "\"input\": \"4.0\"", "input"),
        ("\"input\": \"4\"", "\"input\": \"-4\"", "input"),
        ("\"to\": 1440", "\"to\": 1339", "to"),
    ] {
        let changed = table.replacen(from, to, 1);
        assert_ne!(changed, table, "{from}");
        let refused = Table::read(changed.as_bytes()).unwrap_err();
        assert!(refused.contains(said), "{refused}");
    }
}

const BULLETIN: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\r\n\
<Tarih_Date Tarih=\"24.12.2026\" Date=\"12/24/2026\"  Bulten_No=\"2026/243\" >\r\n\
\t<Currency CrossOrder=\"1\" Kod=\"AUD\" CurrencyCode=\"AUD\">\r\n\
\t\t<Unit>1</Unit><ForexBuying>33.1</ForexBuying><ForexSelling>33.2</ForexSelling>\r\n\
\t</Currency>\r\n\
\t<Currency CrossOrder=\"0\" Kod=\"USD\" CurrencyCode=\"USD\">\r\n\
\t\t<Unit>1</Unit>\r\n\t\t<Isim>ABD DOLARI</Isim>\r\n\
\t\t<ForexBuying>51.4100</ForexBuying>\r\n\t\t<ForexSelling>51.5072</ForexSelling>\r\n\
\t\t<BanknoteSelling>51.6</BanknoteSelling>\r\n\t</Currency>\r\n</Tarih_Date>\r\n";

#[test]
fn a_bulletin_that_a_person_saved_gives_the_rate() {
    let wanted = Rate::by_hand(dec("51.5072"), day("2026-12-24"), "TCMB 2026/243");
    assert_eq!(Rate::from_bulletin(BULLETIN.as_bytes()), wanted);
    let round = BULLETIN.replace("51.5072", "51.5000");
    let round = Rate::from_bulletin(round.as_bytes()).unwrap();
    assert_eq!(round.lira(), dec("51.5"));
    for (from, to) in [
        ("CurrencyCode=\"USD\"", "CurrencyCode=\"EUR\""),
        (
            "<Unit>1</Unit>\r\n\t\t<Isim>ABD",
            "<Unit>100</Unit>\r\n\t\t<Isim>ABD",
        ),
        ("51.5072", ""),
        ("51.5072", "51,5072"),
        ("24.12.2026", "2026-12-24"),
        ("Bulten_No", "Made_Up"),
        ("<Tarih_Date", "<html"),
    ] {
        let changed = BULLETIN.replace(from, to);
        assert_ne!(changed, BULLETIN);
        assert_eq!(Rate::from_bulletin(changed.as_bytes()), None, "{from}");
    }
    assert_eq!(Rate::from_bulletin(&[0xff, 0xfe]), None);
}
