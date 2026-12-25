//! Laws that hold for every value, on made-up values from a fixed seed, and
//! the named stops.

#![allow(
    clippy::panic,
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects
)]

use mandate_runtime::table::{self, Many, SumOf};
use mandate_runtime::{
    Currency, Date, Dec, Enum, Fault, Int, Json, Money, Month, Origin, Record, Rounding, Sources,
    Value, convert, days_between, ops, portion, text, workdays,
};

struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }

    fn pick<T: Clone>(&mut self, items: &[T]) -> T {
        items[self.below(items.len() as u64) as usize].clone()
    }

    fn dec(&mut self) -> Dec {
        loop {
            let wide = u128::from(self.next()) << 64 | u128::from(self.next());
            let n = (wide >> 1 >> self.below(127)) as i128;
            let n = if self.below(2) == 0 { n } else { -n };
            if let Ok(dec) = Dec::new(n, self.below(19) as u32) {
                return dec;
            }
        }
    }

    fn int(&mut self) -> Int {
        let n = (self.next() >> 11 >> self.below(53)) as i64;
        Int::new(if self.below(2) == 0 { n } else { -n }).unwrap()
    }

    fn currency(&mut self) -> Currency {
        self.pick(&Currency::all().collect::<Vec<_>>())
    }

    fn money(&mut self) -> Money {
        let currency = self.currency();
        loop {
            if let Ok(money) = Money::new(self.dec(), currency) {
                return money;
            }
        }
    }

    fn date(&mut self) -> Date {
        let first = Date::parse("0001-01-01").unwrap();
        first
            .add_days(Int::new(self.below(3_652_059) as i64).unwrap())
            .unwrap()
    }

    fn text(&mut self) -> String {
        let pool: Vec<char> = "aIİıi Σσ\u{307}\u{323}\t\"\\\n\u{1}0.,-1😀ŞÂ"
            .chars()
            .collect();
        (0..self.below(12)).map(|_| self.pick(&pool)).collect()
    }

    fn sources(&mut self) -> Sources {
        let row = Int::new(self.below(1000) as i64 + 1);
        Sources::new(vec![Origin::new("list", "a.xlsx", None, row).unwrap()]).unwrap()
    }

    fn value(&mut self, depth: u64) -> Value {
        match self.below(if depth == 0 { 9 } else { 14 }) {
            0 => Value::Bool(self.below(2) == 0),
            1 => Value::Int(self.int()),
            2 => Value::Dec(self.dec()),
            3 => Value::Money(self.money()),
            4 => Value::Currency(self.currency()),
            5 => Value::Text(self.text()),
            6 => Value::Date(self.date()),
            7 => Value::Month(self.date().month()),
            8 => Value::Enum(Enum::new("Choice", self.pick(&["pay", "dispute"])).unwrap()),
            9 => Value::Option(None),
            10 => Value::Option(Some(Box::new(self.value(depth - 1)))),
            11 => Value::List((0..self.below(4)).map(|_| self.value(depth - 1)).collect()),
            12 => match self.value(depth - 1) {
                Value::Inferred(value) => Value::Inferred(value),
                value => Value::Inferred(Box::new(value)),
            },
            _ => {
                let names = ["a", "b", "source"];
                let fields = names.map(|name| (name.to_owned(), self.value(depth - 1)));
                let record = Value::Record(Record::new(fields).unwrap());
                if self.below(2) == 0 {
                    record.with_sources(Some(&self.sources()))
                } else {
                    record
                }
            }
        }
    }
}

const MODES: [Rounding; 3] = [Rounding::HalfUp, Rounding::HalfEven, Rounding::Down];

#[test]
fn numbers_follow_the_laws_of_arithmetic() {
    let mut random = Random(1);
    for _ in 0..3000 {
        let (a, b) = (random.dec(), random.dec());
        assert_eq!(Dec::parse(&a.to_string()), Ok(a));
        assert_eq!(Dec::from_outside(&a.to_string()), Ok(a));
        assert_eq!(a.plus(b), b.plus(a));
        assert_eq!(a.times(b), b.times(a));
        assert_eq!(a.minus(b).map(Dec::negated), b.minus(a));
        assert_eq!(a.cmp(&b), b.cmp(&a).reverse());
        if let Ok(sum) = a.plus(b) {
            assert_eq!(sum.minus(b), Ok(a));
        }
        if let Ok(difference) = a.minus(b) {
            assert_eq!(difference.cmp(&Dec::ZERO), a.cmp(&b));
        }
        let mode = random.pick(&MODES);
        let digits = Int::new(random.below(19) as i64).unwrap();
        if let Ok(rounded) = a.round(digits, mode) {
            assert!(i64::from(rounded.scale()) <= digits.get());
            assert_eq!(rounded.round(digits, mode), Ok(rounded));
            assert_eq!(a.ratio(1.into_dec(), digits, mode), Ok(rounded));
            assert_eq!(a.negated().round(digits, mode), Ok(rounded.negated()));
        }
    }
}

trait IntoDec {
    fn into_dec(self) -> Dec;
}

impl IntoDec for i32 {
    fn into_dec(self) -> Dec {
        Int::from(self).into()
    }
}

#[test]
fn whole_numbers_divide_without_a_loss() {
    let mut random = Random(2);
    for _ in 0..3000 {
        let (a, b) = (random.int(), random.int());
        let (Ok(quotient), Ok(rest)) = (a.div_floor(b), a.mod_floor(b)) else {
            assert_eq!(b, Int::ZERO);
            continue;
        };
        assert_eq!(quotient.times(b).unwrap().plus(rest), Ok(a));
        assert!(rest.abs() < b.abs());
        assert!(rest == Int::ZERO || (rest < Int::ZERO) == (b < Int::ZERO));
        assert_eq!(Int::parse(&a.to_string()), Ok(a));
    }
}

#[test]
fn an_amount_stays_in_whole_units() {
    let mut random = Random(3);
    for _ in 0..3000 {
        let (m, a, b) = (random.money(), random.dec(), random.dec());
        let mode = random.pick(&MODES);
        let to = random.currency();
        for result in [portion(m, a, b, mode), convert(m, a, to, mode)] {
            match result {
                Ok(money) => assert!(money.amount().scale() <= money.currency().digits()),
                Err(fault) => assert!(matches!(fault, Fault::Overflow | Fault::DivisionByZero)),
            }
        }
        if a != Dec::ZERO {
            assert_eq!(portion(m, a, a, mode), Ok(m));
        }
        let times = m.times(random.int());
        assert!(times.is_ok_and(|x| x.currency() == m.currency()) || times.is_err());
    }
}

#[test]
fn days_are_counted_both_ways() {
    let mut random = Random(4);
    for _ in 0..3000 {
        let (a, b) = (random.date(), random.date());
        assert_eq!(a.add_days(days_between(a, b)), Ok(b));
        assert_eq!(a.cmp(&b), days_between(b, a).cmp(&Int::ZERO));
        assert_eq!(Date::parse(&a.to_string()), Ok(a));
        assert_eq!(Month::parse(&a.month().to_string()), Ok(a.month()));
        let (first, last) = (a.min(b), a.max(b));
        let days = days_between(first, last).get() + 1;
        let work = workdays(first, last, &[]).get();
        assert!((days * 5 / 7 - 2..=days * 5 / 7 + 2).contains(&work));
        assert_eq!(
            workdays(last, first, &[]) == Int::ZERO,
            first != last || work == 0
        );
    }
}

#[test]
fn every_value_is_read_back_from_its_text() {
    let mut random = Random(5);
    for _ in 0..3000 {
        let value = random.value(4);
        let text = value.to_canonical();
        let json = Json::read_canonical(text.as_bytes()).unwrap();
        assert_eq!(json.to_canonical(), text);
        assert_eq!(Value::from_json(&json), Ok(value));
    }
}

#[test]
fn no_pair_of_values_panics() {
    let mut random = Random(6);
    for _ in 0..6000 {
        let (a, b) = (random.value(2), random.value(2));
        for op in [ops::add, ops::sub, ops::mul] {
            let _ = op(&a, &b);
        }
        let _ = (ops::negate(&a), ops::abs(&a), ops::compare(&a, &b));
        let _ = ops::is_in(&a, std::slice::from_ref(&b));
        let _ = text::mentions(&random.text(), &a);
        if let (Ok(same), Ok(x), Ok(y)) =
            (ops::equal(&a, &b), table::key_text(&a), table::key_text(&b))
        {
            assert_eq!(same, x == y);
        }
    }
}

#[test]
fn no_bytes_panic_the_reader() {
    let mut random = Random(7);
    let pieces = [
        "{",
        "}",
        "[",
        "]",
        ",",
        ":",
        "\"",
        "\\",
        "\\u",
        "d83d",
        "de00",
        "$dec",
        "$row",
        "1",
        "-",
        "0",
        ".",
        "e",
        "+",
        "9999999999",
        "null",
        "true",
        " ",
        "ş",
        "\"a\"",
        "\"$dec\":\"1.5\"",
    ];
    for _ in 0..20000 {
        let text: String = (0..random.below(9)).map(|_| random.pick(&pieces)).collect();
        for read in [Json::read, Json::read_outside] {
            if let Ok(json) = read(text.as_bytes()) {
                let _ = Value::from_json(&json);
            }
        }
        let _ = (
            Dec::parse(&text),
            Dec::from_outside(&text),
            Int::parse(&text),
        );
        let _ = (
            Date::parse(&text),
            Month::parse(&text),
            Int::from_outside(&text),
        );
    }
    let deep = "[".repeat(100_000);
    assert_eq!(Json::read(deep.as_bytes()), Err(Fault::Depth));
}

#[test]
fn no_row_is_lost_or_made() {
    let mut random = Random(8);
    for _ in 0..500 {
        let mut table = |size| -> Vec<Value> {
            (0..random.below(size))
                .map(|_| Value::Int(Int::from(random.below(6) as i32)))
                .collect()
        };
        let (left, right) = (table(12), table(12));
        let key = |row: &Value| Ok::<_, Fault>(row.clone());
        let unique = table::unique(&left, key).unwrap();
        assert_eq!(unique.kept.len() + unique.repeated.len(), left.len());
        let accept = |_: &Value, _: &Value| Ok(vec![]);
        let sets = table::match_exact(&left, &right, key, key, accept, Many::No).unwrap();
        let count = |rows: &[Value], side: &str| -> usize {
            rows.iter()
                .map(|row| match row.field(side).unwrap() {
                    Value::List(rows) => rows.len(),
                    _ => 1,
                })
                .sum()
        };
        for (side, only, all) in [
            ("left", &sets.only_left, &left),
            ("right", &sets.only_right, &right),
        ] {
            let told = count(&sets.matched, side) + count(&sets.ambiguous, side) + only.len();
            assert_eq!(told, all.len());
        }
        let checked = table::check(&left, |row| {
            Ok::<_, Fault>(if ops::equal(row, &Value::Int(1.into()))? {
                vec!["not one".to_owned()]
            } else {
                vec![]
            })
        })
        .unwrap();
        assert_eq!(checked.accepted.len() + checked.open.len(), left.len());
    }
}

fn money(amount: &str, currency: &str) -> Value {
    Value::Money(Money::parse(amount, currency).unwrap())
}

fn itself(row: &Value) -> Result<Value, Fault> {
    Ok(row.clone())
}

#[test]
fn a_stop_carries_its_name() {
    let (one, half) = (Value::Int(1.into()), Value::Dec(Dec::parse("0.5").unwrap()));
    let (lira, dollar) = (money("1", "TRY"), money("1", "USD"));
    let words = Value::Text("a".to_owned());
    let none = Value::Option(None);
    let guess = Value::Inferred(Box::new(one.clone()));
    let greatest = Value::Int(Int::MAX);
    assert_eq!(ops::add(&greatest, &one), Err(Fault::Overflow));
    assert_eq!(ops::add(&lira, &dollar), Err(Fault::CurrencyMismatch));
    assert_eq!(ops::compare(&lira, &dollar), Err(Fault::CurrencyMismatch));
    assert_eq!(ops::equal(&lira, &dollar), Ok(false));
    assert_eq!(ops::equal(&one, &Value::Dec(1.into_dec())), Ok(true));
    assert_eq!(ops::mul(&lira, &half), Err(Fault::TypeError));
    assert_eq!(
        ops::mul(&Value::Int(3.into()), &lira),
        Ok(money("3", "TRY"))
    );
    assert_eq!(ops::add(&words, &words), Err(Fault::TypeError));
    assert_eq!(ops::compare(&words, &words), Err(Fault::TypeError));
    assert_eq!(ops::equal(&one, &words), Err(Fault::TypeError));
    assert_eq!(ops::equal(&none, &none), Err(Fault::TypeError));
    assert_eq!(ops::equal(&guess, &one), Err(Fault::NotAccepted));
    assert_eq!(ops::add(&guess, &one), Err(Fault::NotAccepted));
    assert_eq!(table::key_text(&none), Err(Fault::TypeError));
    let numbers = [one.clone(), half.clone()];
    assert_eq!(ops::is_in(&one, &numbers), Ok(true));
    assert_eq!(ops::is_in(&Value::Int(2.into()), &numbers), Ok(false));
    assert_eq!(ops::is_in(&one, &[]), Ok(false));
    let inside = Value::List(vec![guess.clone()]);
    for list in [&[][..], &numbers[..]] {
        assert_eq!(ops::is_in(&guess, list), Err(Fault::NotAccepted));
        assert_eq!(ops::is_in(&inside, list), Err(Fault::NotAccepted));
        assert_eq!(ops::is_in(&none, list), Err(Fault::TypeError));
    }
    let mixed = [one.clone(), words.clone()];
    assert_eq!(ops::is_in(&one, &mixed), Err(Fault::TypeError));
    let sum = |rows: &[Value], of| table::sum(rows, of, itself);
    assert_eq!(sum(&[], SumOf::AnyMoney), Err(Fault::EmptySum));
    let zero = SumOf::Money(Currency::parse("TRY").unwrap());
    assert_eq!(sum(&[], zero), Ok(money("0", "TRY")));
    assert_eq!(sum(&[], SumOf::Int), Ok(Value::Int(Int::ZERO)));
    let mixed = [lira.clone(), dollar];
    assert_eq!(sum(&mixed, SumOf::AnyMoney), Err(Fault::CurrencyMismatch));
    let back = [greatest.clone(), one.clone(), Value::Int((-1).into())];
    assert_eq!(sum(&back, SumOf::Int), Ok(greatest.clone()));
    assert_eq!(sum(&back[..2], SumOf::Int), Err(Fault::Overflow));
    assert_eq!(table::min::<Fault>(&[], itself), Ok(None));
    assert_eq!(table::min(&back, itself), Ok(Some(back[2].clone())));
    assert_eq!(table::max(&back, itself), Ok(Some(greatest)));
    let sorted = table::sort(&mixed, &[false], |row| Ok::<_, Fault>(vec![row.clone()]));
    assert_eq!(sorted, Err(Fault::CurrencyMismatch));
}

#[test]
fn a_text_function_counts_characters() {
    let slice = |a: i32, b: i32| text::slice("aş😀b", a.into(), b.into());
    assert_eq!(slice(1, 3).as_deref(), Ok("ş😀"));
    assert_eq!(slice(2, 99).as_deref(), Ok("😀b"));
    assert_eq!(slice(9, 99).as_deref(), Ok(""));
    assert_eq!(slice(-1, 2), Err(Fault::SliceRange));
    assert_eq!(slice(3, 2), Err(Fault::SliceRange));
    assert_eq!(text::len("aş😀b"), Ok(4.into()));
    assert_eq!(text::digits("TR 12-3٤"), "123");
    assert!(!text::contains("a", "") && !text::starts_with("a", ""));
    assert!(text::contains("abc", "bc") && !text::starts_with("abc", "bc"));
    assert_eq!(text::replace("abab", "", "x"), "abab");
    assert_eq!(text::replace("abab", "a", ""), "bb");
    let list = ["a", "b"].map(|t| Value::Text(t.to_owned()));
    assert_eq!(text::join(&list, "; ").as_deref(), Ok("a; b"));
    assert_eq!(text::join(&[Value::Bool(true)], ""), Err(Fault::TypeError));
}

#[test]
fn a_table_function_reads_every_row_and_keeps_its_origin() {
    let mut random = Random(9);
    let sources = random.sources();
    let record = |n: i32| Record::new([("n".to_owned(), Value::Int(n.into()))]).unwrap();
    let row = Value::Record(record(1)).with_sources(Some(&sources));
    let table = [row.clone(), Value::Record(record(2))];
    let made = table::select(&table, |_| Ok::<_, Fault>(Value::Record(record(3)))).unwrap();
    assert_eq!(made[0].sources(), Some(&sources));
    assert_eq!(made[1].sources(), None);
    assert_eq!(row.field("source"), Ok(Value::Source(sources)));
    assert_eq!(row.field("m"), Err(Fault::UnknownRecordField));
    let kept = table::filter(&table, |row| ops::equal(&row.field("n")?, &1.into_value()));
    assert_eq!(kept, Ok(vec![row]));
    let mut seen = 0;
    let mut test = |answer: bool| {
        seen += 1;
        Ok::<_, Fault>(answer)
    };
    assert_eq!(table::any(&table, |_| test(true)), Ok(true));
    assert_eq!(table::all(&table, |_| test(false)), Ok(false));
    assert_eq!(seen, 4);
}

#[test]
fn model_output_keeps_the_origin_of_its_row() {
    let mut random = Random(10);
    let sources = random.sources();
    let guess = Value::Record(Record::new([("n".to_owned(), 1.into_value())]).unwrap());
    let reading = Record::new([("value".to_owned(), Value::Inferred(Box::new(guess.clone())))]);
    let row = Value::Record(reading.unwrap()).with_sources(Some(&sources));
    let taken = table::select(&[row], |row| row.field("value")).unwrap();
    let expected = Value::Inferred(Box::new(guess.with_sources(Some(&sources))));
    assert_eq!(taken, [expected]);
    assert_eq!(taken[0].sources(), Some(&sources));
    assert_eq!(taken[0].field("n"), Err(Fault::NotAccepted));
    assert_eq!(taken[0].field("source"), Err(Fault::NotAccepted));
    let json = Json::read(taken[0].to_canonical().as_bytes()).unwrap();
    assert_eq!(Value::from_json(&json).as_ref(), Ok(&taken[0]));
    let sets = table::check(&taken, |_| Ok::<_, Fault>(vec![])).unwrap();
    assert_eq!(sets.accepted[0].sources(), Some(&sources));
    let sets = table::check(&taken, |_| Ok::<_, Fault>(vec!["seen".to_owned()])).unwrap();
    assert_eq!(sets.open[0].sources(), Some(&sources));
    let key = |_: &Value| Ok::<_, Fault>(1.into_value());
    let grouped = table::group(&taken, key, |_, rows| Ok(rows[0].clone())).unwrap();
    assert_eq!(grouped, taken);
}

trait IntoValue {
    fn into_value(self) -> Value;
}

impl IntoValue for i32 {
    fn into_value(self) -> Value {
        Value::Int(self.into())
    }
}
