//! The arithmetic of `mandate-runtime` against exact fractions: the same
//! number, or a stop exactly where the number cannot be held.

use mandate_runtime::table::{SumOf, sum};
use mandate_runtime::{Currency, Dec, Fault, Int, Money, Rounding, Value, convert, portion};

use crate::harness::{cases, random_of};
use crate::random::Random;
use crate::rational::Ratio;

const MOST_INT: i64 = (1 << 53) - 1;
const MODES: [&str; 3] = ["half_up", "half_even", "down"];

/// Numbers of every size, and more of those near a limit or near a half.
fn dec(random: &mut Random) -> Dec {
    loop {
        let wide = u128::from(random.next()) << 64 | u128::from(random.next());
        let n = match random.below(6) {
            0 => i128::MAX - random.below(3) as i128,
            1 => 10i128.pow(random.below(38) as u32) * random.between(1, 9) as i128,
            2 => 5 * 10i128.pow(random.below(37) as u32) + random.between(-1, 1) as i128,
            3 => random.between(0, 10) as i128,
            _ => (wide >> 1 >> random.below(127)) as i128,
        };
        let n = if random.one_in(2) { n } else { -n };
        if let Ok(dec) = Dec::new(n, random.below(19) as u32) {
            return dec;
        }
    }
}

fn int(random: &mut Random) -> Int {
    let n = match random.below(3) {
        0 => MOST_INT - random.below(3) as i64,
        _ => (random.next() >> 11 >> random.below(53)) as i64,
    };
    Int::new(if random.one_in(2) { n } else { -n }).unwrap()
}

fn money(random: &mut Random) -> Money {
    let all: Vec<Currency> = Currency::all().collect();
    let currency = *random.pick(&all);
    loop {
        if let Ok(money) = Money::new(dec(random), currency) {
            return money;
        }
    }
}

fn exact(n: Dec) -> Ratio {
    Ratio::new(n.coefficient(), n.scale())
}

fn whole(n: Int) -> Ratio {
    Ratio::new(n.get().into(), 0)
}

fn pair(n: Dec) -> (i128, u32) {
    (n.coefficient(), n.scale())
}

fn held(what: &str, given: Result<Dec, Fault>, wanted: Option<(i128, u32)>) {
    match (given, wanted) {
        (Ok(given), Some(wanted)) if pair(given) == wanted => {}
        (Err(Fault::Overflow), None) => {}
        other => panic!("{what}: {other:?}"),
    }
}

#[test]
fn decimals_are_exact_or_stop() {
    let mut done = 0;
    for case in cases() {
        let mut random = random_of("exact_decimals", case);
        let (a, b, c) = (dec(&mut random), dec(&mut random), dec(&mut random));
        let (x, y, z) = (exact(a), exact(b), exact(c));
        let places = random.below(19) as u32;
        let digits = Int::new(places.into()).unwrap();
        let mode = *random.pick(&MODES);
        let rounding = Rounding::from_name(mode).unwrap();
        let told = format!("case {case}: {a}, {b}, {c}, {places} {mode}");
        held(&told, a.plus(b), x.plus(&y).exact(18));
        held(&told, a.minus(b), x.plus(&exact(b.negated())).exact(18));
        held(&told, a.times(b), x.times(&y).exact(18));
        assert_eq!(a.cmp(&b), x.compare(&y), "{told}");
        held(&told, a.round(digits, rounding), x.rounded(places, mode));
        if b == Dec::ZERO {
            assert_eq!(
                a.ratio(b, digits, rounding),
                Err(Fault::DivisionByZero),
                "{told}"
            );
        } else {
            let ratio = x.times(&y.turned());
            held(
                &told,
                a.ratio(b, digits, rounding),
                ratio.rounded(places, mode),
            );
        }
        let rows = [a, b, c].map(Value::Dec);
        let total =
            sum::<Fault>(&rows, SumOf::Dec, |row| Ok(row.clone())).map(|total| match total {
                Value::Dec(total) => total,
                other => panic!("{other:?}"),
            });
        held(&told, total, x.plus(&y).plus(&z).exact(18));
        assert_eq!(Dec::parse(&a.to_string()), Ok(a), "{told}");
        done += 1;
    }
    println!("exact decimals: {done} cases");
}

#[test]
fn amounts_are_exact_or_stop() {
    let mut done = 0;
    for case in cases() {
        let mut random = random_of("exact_amounts", case);
        let (m, n, times) = (money(&mut random), money(&mut random), int(&mut random));
        let (a, b, to) = (dec(&mut random), dec(&mut random), n.currency());
        let mode = *random.pick(&MODES);
        let rounding = Rounding::from_name(mode).unwrap();
        let told = format!(
            "case {case}: {} {}, {a}, {b}, {times}, {}",
            m.amount(),
            m.currency(),
            to
        );
        let x = exact(m.amount());
        let amount = |result: Result<Money, Fault>, currency: Currency| {
            result.map(|money| {
                assert_eq!(money.currency(), currency, "{told}");
                money.amount()
            })
        };
        let own = m.currency();
        held(
            &told,
            amount(m.times(times), own),
            x.times(&whole(times)).exact(18),
        );
        let rated = x.times(&exact(a));
        held(
            &told,
            amount(convert(m, a, to, rounding), to),
            rated.rounded(to.digits(), mode),
        );
        let part = portion(m, a, b, rounding);
        if b == Dec::ZERO {
            assert_eq!(part, Err(Fault::DivisionByZero), "{told}");
        } else {
            let wanted = rated.times(&exact(b).turned()).rounded(own.digits(), mode);
            held(&told, amount(part, own), wanted);
        }
        if own == to {
            held(
                &told,
                amount(m.plus(n), own),
                x.plus(&exact(n.amount())).exact(18),
            );
            held(
                &told,
                amount(m.minus(n), own),
                x.plus(&exact(n.negated().amount())).exact(18),
            );
        } else {
            assert_eq!(m.plus(n), Err(Fault::CurrencyMismatch), "{told}");
        }
        done += 1;
    }
    println!("exact amounts: {done} cases");
}

#[test]
fn whole_numbers_are_exact_or_stop() {
    let mut done = 0;
    for case in cases() {
        let mut random = random_of("exact_whole", case);
        let (a, b) = (int(&mut random), int(&mut random));
        let (x, y) = (whole(a), whole(b));
        let told = format!("case {case}: {a}, {b}");
        let fits = |ratio: Ratio| {
            let (n, _) = ratio.exact(0).unwrap();
            i64::try_from(n)
                .ok()
                .and_then(Int::new)
                .ok_or(Fault::Overflow)
        };
        assert_eq!(a.plus(b), fits(x.plus(&y)), "{told}");
        assert_eq!(a.minus(b), fits(x.plus(&whole(b.negated()))), "{told}");
        assert_eq!(a.times(b), fits(x.times(&y)), "{told}");
        if b == Int::ZERO {
            assert_eq!(a.div_floor(b), Err(Fault::DivisionByZero));
            assert_eq!(a.mod_floor(b), Err(Fault::DivisionByZero));
        } else {
            let (quotient, rest) = (a.div_floor(b).unwrap(), a.mod_floor(b).unwrap());
            let again = whole(quotient).times(&y).plus(&whole(rest));
            assert!(again.compare(&x).is_eq(), "{told}");
            assert!(rest.abs() < b.abs(), "{told}");
            assert!(
                rest == Int::ZERO || (rest < Int::ZERO) == (b < Int::ZERO),
                "{told}"
            );
        }
        done += 1;
    }
    println!("exact whole numbers: {done} cases");
}

/// A number as a file, a model or an adapter writes it, exponent and all.
#[test]
fn a_number_from_outside_is_read_exactly_or_refused() {
    let mut done = 0;
    for case in cases() {
        let mut random = random_of("exact_outside", case);
        let digits = |random: &mut Random, most: usize| {
            let n = 1 + random.below(most);
            (0..n)
                .map(|_| *random.pick(b"0001234567899") as char)
                .collect::<String>()
        };
        let head = digits(&mut random, 25);
        let head = head.trim_start_matches('0');
        let head = if head.is_empty() { "0" } else { head };
        let tail = if random.one_in(2) {
            digits(&mut random, 25)
        } else {
            String::new()
        };
        let power = if random.one_in(2) {
            random.between(-45, 45) as i32
        } else {
            0
        };
        let sign = if random.one_in(2) { "-" } else { "" };
        let mut text = format!("{sign}{head}");
        if !tail.is_empty() {
            text = format!("{text}.{tail}");
        }
        if power != 0 {
            text = format!("{text}e{power}");
        }
        let scale = tail.len() as i32 - power;
        let all = format!("{head}{tail}");
        let all = all.trim_start_matches('0');
        let kept = all.trim_end_matches('0');
        let scale = if kept.is_empty() {
            0
        } else {
            scale - (all.len() - kept.len()) as i32
        };
        let wanted = (|| {
            let shift = u32::try_from(-scale).unwrap_or(0);
            let digits: i128 = if kept.is_empty() {
                0
            } else {
                kept.parse().ok()?
            };
            let digits = digits.checked_mul(10i128.checked_pow(shift).unwrap_or(0))?;
            let is_lost = digits == 0 && !kept.is_empty();
            let scale = u32::try_from(scale.max(0)).unwrap();
            let digits = if sign.is_empty() { digits } else { -digits };
            (scale <= 18 && !is_lost).then_some((digits, scale))
        })();
        let given = Dec::from_outside(&text).ok().map(pair);
        assert_eq!(given, wanted, "case {case}: {text}");
        done += 1;
    }
    println!("exact numbers from outside: {done} cases");
}
