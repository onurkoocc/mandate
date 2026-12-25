use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use mandate_runtime::Json;

use crate::RehearseFault;
use crate::changes::Aspect;
use crate::fields::{number, object};
use crate::map::{Map, Role};
use crate::side::{File, Seen, Side, Unit, ValueOf, key, side};

/// How a result differs from the key.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    /// The program matched a unit that the key does not match.
    SilentMatch,
    /// The unit is not in the result.
    Missing,
    /// The program matched the unit with another partner.
    WrongLink,
    /// A value of the unit is another one.
    OtherValue,
    /// The word in the place of the set is none of the map.
    UnknownSet,
    /// The result has the unit more than once.
    Twice,
    /// The result has the unit in more than one set.
    TwoSets,
    /// The key does not have the unit.
    Extra,
    /// The key matches the unit and the program says that it has no partner.
    MissedMatch,
    /// The unit is in another set, and neither side matches it.
    OtherSet,
    /// The result does not say with what the unit was matched.
    LinkNotGiven,
    /// The program asks about a unit that the key matches.
    NeedlessQuestion,
    /// A reason of the key is not in the result.
    MissingReason,
    /// The result has a reason that the key does not have.
    ExtraReason,
}

impl Kind {
    /// Every kind, the gravest first.
    pub const ALL: [Kind; 14] = [
        Kind::SilentMatch,
        Kind::Missing,
        Kind::WrongLink,
        Kind::OtherValue,
        Kind::UnknownSet,
        Kind::Twice,
        Kind::TwoSets,
        Kind::Extra,
        Kind::MissedMatch,
        Kind::OtherSet,
        Kind::LinkNotGiven,
        Kind::NeedlessQuestion,
        Kind::MissingReason,
        Kind::ExtraReason,
    ];

    /// Its name.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Kind::SilentMatch => "silent_match",
            Kind::Missing => "missing",
            Kind::WrongLink => "wrong_link",
            Kind::OtherValue => "other_value",
            Kind::UnknownSet => "unknown_set",
            Kind::Twice => "twice",
            Kind::TwoSets => "two_sets",
            Kind::Extra => "extra",
            Kind::MissedMatch => "missed_match",
            Kind::OtherSet => "other_set",
            Kind::LinkNotGiven => "link_not_given",
            Kind::NeedlessQuestion => "needless_question",
            Kind::MissingReason => "missing_reason",
            Kind::ExtraReason => "extra_reason",
        }
    }
}

/// One difference, with what both sides say and where they say it. It quotes
/// the key, so it is for a person and never for a model that writes programs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Difference {
    /// How they differ.
    pub kind: Kind,
    /// The unit.
    pub unit: Unit,
    /// The name of the value, for [`Kind::OtherValue`].
    pub value: Option<String>,
    /// What the key says. Empty when it does not have the unit.
    pub key: String,
    /// What the result says. Empty when it does not have the unit.
    pub result: String,
    /// Where the key says it.
    pub key_places: Vec<String>,
    /// Where the result says it.
    pub result_places: Vec<String>,
    /// No question led a person to it.
    pub silent: bool,
    /// The program was wrong by itself, or a unit is not there exactly once.
    pub error: bool,
}

impl Difference {
    /// The name under which a person says that the key is wrong here.
    #[must_use]
    pub fn id(&self) -> String {
        let value = self.value.iter().map(|value| format!("/{value}"));
        let value: String = value.collect();
        format!(
            "{}/{}/{}{value}",
            self.kind.name(),
            self.unit.kind,
            self.unit.id
        )
    }
}

/// Something of a unit that the program settled itself and that only one side
/// says, or that the sides say of different groups. Whether it is right is
/// not known.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Uncompared {
    /// The unit.
    pub unit: Unit,
    /// What of it: a value or the partner.
    pub aspect: Aspect,
}

/// The highest rate of silent errors that fits a month without one, at 95 %:
/// three in the number of documents.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UpperLimit {
    /// The documents that the program settled itself and the key judges.
    pub documents: usize,
    /// `3 / documents`, rounded up to hundredths of a percent, 100 % at most.
    pub hundredths_of_percent: usize,
}

impl fmt::Display for UpperLimit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let whole = self.hundredths_of_percent / 100;
        let rest = self.hundredths_of_percent % 100;
        write!(f, "{whole}.{rest:02} %")
    }
}

/// The numbers of a comparison. They quote nothing of the key.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Numbers {
    /// The units of the key.
    pub units: usize,
    /// The units that the key leaves open: it does not judge them.
    pub open: usize,
    /// The units that the key leaves to a question.
    pub to_ask: usize,
    /// The units with a silent error: a wrong match, partner or value that
    /// no question led to, an unknown set, or no trace of the unit at all.
    pub silent: usize,
    /// The units with any error of the program: these, and those that are
    /// there twice, too many, or in a wrong set without a question.
    pub errors: usize,
    /// The units that both the key and the program ask about.
    pub asked_rightly: usize,
    /// The units that the key matches and the program asks about.
    pub asked_needlessly: usize,
    /// The documents that the program settled itself and the key judges.
    pub settled: usize,
    /// The values that were compared.
    pub values: usize,
    /// The units that the program settled itself, with a value or a partner
    /// that could not be compared.
    pub uncompared: usize,
    /// The rows of the key that name no unit. The upper limit does not count
    /// them.
    pub other_rows_of_key: usize,
    /// The rows of the result that name no unit.
    pub other_rows_of_result: usize,
    /// The differences of each kind that there is.
    pub kinds: BTreeMap<Kind, usize>,
}

impl Numbers {
    /// How many differences of a kind there are.
    #[must_use]
    pub fn of(&self, kind: Kind) -> usize {
        self.kinds.get(&kind).copied().unwrap_or(0)
    }

    /// The units that are missing or there more than once.
    #[must_use]
    pub fn missing_or_twice(&self) -> usize {
        self.of(Kind::Missing).saturating_add(self.of(Kind::Twice))
    }

    /// Whether every unit of the key, and no other, is there exactly once and
    /// in a known set.
    #[must_use]
    pub fn conserved(&self) -> bool {
        [Kind::Missing, Kind::Twice, Kind::Extra, Kind::UnknownSet]
            .into_iter()
            .all(|kind| self.of(kind) == 0)
    }

    /// The upper limit: only without an error, only when everything that the
    /// program settled could be compared, and only when it settled a document
    /// itself.
    #[must_use]
    pub fn upper_limit(&self) -> Option<UpperLimit> {
        if self.errors > 0 || self.uncompared > 0 || self.settled == 0 {
            return None;
        }
        Some(UpperLimit {
            documents: self.settled,
            hundredths_of_percent: 30_000_usize.div_ceil(self.settled).min(10_000),
        })
    }

    /// The numbers as JSON.
    #[must_use]
    pub fn to_json(&self) -> Json {
        let kinds = self.kinds.iter();
        let kinds = kinds.map(|(kind, count)| (kind.name().to_owned(), number(count)));
        let limit = self.upper_limit().map_or(Json::Null, |limit| {
            object([
                ("documents", number(limit.documents)),
                ("hundredths_of_percent", number(limit.hundredths_of_percent)),
            ])
        });
        object([
            ("units", number(self.units)),
            ("open", number(self.open)),
            ("to_ask", number(self.to_ask)),
            ("silent", number(self.silent)),
            ("errors", number(self.errors)),
            ("asked_rightly", number(self.asked_rightly)),
            ("asked_needlessly", number(self.asked_needlessly)),
            ("missing_or_twice", number(self.missing_or_twice())),
            ("settled", number(self.settled)),
            ("values", number(self.values)),
            ("uncompared", number(self.uncompared)),
            ("other_rows_of_key", number(self.other_rows_of_key)),
            ("other_rows_of_result", number(self.other_rows_of_result)),
            ("conserved", Json::Bool(self.conserved())),
            ("kinds", Json::Object(kinds.collect())),
            ("upper_limit", limit),
        ])
    }
}

/// The result beside the key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Comparison {
    /// The numbers.
    pub numbers: Numbers,
    /// The differences, the gravest kind first and then as the key has them.
    pub differences: Vec<Difference>,
    /// What could not be compared, as the key has the units.
    pub uncompared: Vec<Uncompared>,
    /// The rows of the key that name no unit, such as a total. They are not
    /// compared.
    pub other_rows_of_key: Vec<String>,
    /// The rows of the result that name no unit.
    pub other_rows_of_result: Vec<String>,
}

pub(crate) fn listed<T: fmt::Display>(items: impl IntoIterator<Item = T>) -> String {
    let items: Vec<String> = items.into_iter().map(|item| item.to_string()).collect();
    items.join(", ")
}

pub(crate) fn set_of(seen: &Seen) -> &str {
    match &seen.set {
        Ok(set) | Err(set) => set,
    }
}

fn said(seen: &Seen) -> String {
    let set = set_of(seen);
    match &seen.reasons {
        Some(reasons) if !reasons.is_empty() => format!("{set}: {}", listed(reasons)),
        _ => set.to_owned(),
    }
}

struct Judge<'a> {
    map: &'a Map,
    result: &'a Side,
    known: BTreeSet<&'a Unit>,
    values: usize,
    uncompared: Vec<Uncompared>,
    out: Vec<Difference>,
}

impl Judge<'_> {
    fn role(&self, seen: &Seen) -> Option<Role> {
        seen.set.as_ref().ok().map(|set| self.map.role(set))
    }

    /// Whether the program settled the unit without a question.
    fn settled(&self, all: &[Seen]) -> bool {
        all.iter().any(|seen| self.role(seen) != Some(Role::Ask))
    }

    fn add(&mut self, kind: Kind, want: Option<&Seen>, all: &[Seen], words: (String, String)) {
        let Some(unit) = want.or(all.first()).map(|seen| seen.unit.clone()) else {
            return;
        };
        let settled = self.settled(all);
        let silent = match kind {
            Kind::SilentMatch | Kind::Missing | Kind::WrongLink | Kind::UnknownSet => true,
            Kind::OtherValue => settled,
            _ => false,
        };
        let error = match kind {
            Kind::Twice | Kind::TwoSets | Kind::Extra => true,
            Kind::ExtraReason => false,
            _ => silent || settled,
        };
        self.out.push(Difference {
            kind,
            unit,
            value: None,
            key: words.0,
            result: words.1,
            key_places: want.map(|seen| seen.places.clone()).unwrap_or_default(),
            result_places: all.iter().flat_map(|seen| seen.places.clone()).collect(),
            silent,
            error,
        });
    }

    /// Compares one unit of the key and says whether both sides ask about it.
    fn unit(&mut self, want: &Seen) -> bool {
        let result = self.result;
        let all = result.of(&want.unit);
        let sets = |all: &[Seen]| {
            let sets: BTreeSet<&str> = all.iter().map(set_of).collect();
            listed(sets)
        };
        let Some(last) = all.last() else {
            self.add(Kind::Missing, Some(want), all, (said(want), String::new()));
            return false;
        };
        if all.len() > 1 {
            let words = (said(want), format!("{} times: {}", all.len(), sets(all)));
            self.add(Kind::Twice, Some(want), all, words);
        }
        if all.iter().any(|seen| set_of(seen) != set_of(last)) {
            self.add(Kind::TwoSets, Some(want), all, (said(want), sets(all)));
        }
        if all.iter().any(|seen| seen.set.is_err()) {
            self.add(Kind::UnknownSet, Some(want), all, (said(want), sets(all)));
            return false;
        }
        let wanted = self.role(want).unwrap_or(Role::Open);
        if wanted == Role::Open {
            return false;
        }
        self.values(want, all);
        let matched = all.iter().any(|seen| self.role(seen) == Some(Role::Match));
        if wanted != Role::Match && matched {
            self.add(Kind::SilentMatch, Some(want), all, (said(want), sets(all)));
            return false;
        }
        let role = self.role(last);
        if want.set != last.set {
            let kind = match (wanted, role) {
                (Role::Match, Some(Role::Ask)) => Kind::NeedlessQuestion,
                (Role::Match, Some(Role::Alone)) => Kind::MissedMatch,
                _ => Kind::OtherSet,
            };
            self.add(kind, Some(want), all, (said(want), said(last)));
            return wanted == Role::Ask && role == Some(Role::Ask);
        }
        self.reasons(want, last, all);
        if wanted == Role::Match {
            self.links(want, last, all);
        }
        wanted == Role::Ask
    }

    /// Notes what only one side says of a unit that nobody was asked about.
    fn skip(&mut self, want: &Seen, all: &[Seen], aspect: Aspect) {
        let unit = want.unit.clone();
        let one = Uncompared { unit, aspect };
        if self.settled(all) && !self.uncompared.contains(&one) {
            self.uncompared.push(one);
        }
    }

    fn values(&mut self, want: &Seen, all: &[Seen]) {
        let told = all.iter().flat_map(|seen| seen.values.keys());
        let names: BTreeSet<&ValueOf> = want.values.keys().chain(told).collect();
        for of in names {
            let told = all.iter().filter_map(|seen| seen.values.get(of));
            let told: BTreeSet<Option<&str>> = told.map(Option::as_deref).collect();
            let value = want.values.get(of).and_then(Option::as_ref);
            let Some(value) = value.filter(|_| !told.is_empty()) else {
                if value.is_some() || told.iter().any(Option::is_some) {
                    self.skip(want, all, Aspect::Value(of.0.clone()));
                }
                continue;
            };
            self.values = self.values.saturating_add(1);
            if told.iter().any(|found| *found != Some(value)) {
                let told = told.iter().map(|found| found.unwrap_or("nothing"));
                let words = (value.clone(), listed(told));
                self.add(Kind::OtherValue, Some(want), all, words);
                if let Some(made) = self.out.last_mut() {
                    made.value = Some(of.0.clone());
                }
            }
        }
    }

    fn reasons(&mut self, want: &Seen, last: &Seen, all: &[Seen]) {
        let (Some(wanted), Some(found)) = (&want.reasons, &last.reasons) else {
            return;
        };
        for (kind, differs) in [
            (Kind::MissingReason, !wanted.is_subset(found)),
            (Kind::ExtraReason, !found.is_subset(wanted)),
        ] {
            if differs {
                self.add(kind, Some(want), all, (listed(wanted), listed(found)));
            }
        }
    }

    fn links(&mut self, want: &Seen, last: &Seen, all: &[Seen]) {
        if !self.map.links || want.links.is_empty() {
            if self.map.links || !want.links.is_empty() || !last.links.is_empty() {
                self.skip(want, all, Aspect::Link);
            }
            return;
        }
        let known = last.links.iter().all(|unit| self.known.contains(unit));
        let kind = if last.links.is_empty() || !known {
            Kind::LinkNotGiven
        } else if last.links != want.links {
            Kind::WrongLink
        } else {
            return;
        };
        self.add(
            kind,
            Some(want),
            all,
            (listed(&want.links), listed(&last.links)),
        );
    }
}

/// Compares the planned file with the finished table.
///
/// # Errors
///
/// When one of them cannot be read as the map says, when the map leaves out
/// a sheet, when two rows of the key disagree (`key_disagrees`), or when one
/// name stands for two files or two lists (`same_name`). Then there are no
/// numbers at all.
pub fn compare(
    map: &Map,
    finished: File<'_>,
    planned: File<'_>,
) -> Result<Comparison, RehearseFault> {
    let result = side(planned, map, &map.result)?;
    let (wanted, other_rows_of_key) = key(finished, map, &[&result])?;
    let mut judge = Judge {
        map,
        result: &result,
        known: wanted.iter().map(|seen| &seen.unit).collect(),
        values: 0,
        uncompared: Vec::new(),
        out: Vec::new(),
    };
    let mut numbers = Numbers {
        units: wanted.len(),
        other_rows_of_key: other_rows_of_key.len(),
        other_rows_of_result: result.other_rows.len(),
        ..Numbers::default()
    };
    for want in &wanted {
        if judge.unit(want) {
            numbers.asked_rightly = numbers.asked_rightly.saturating_add(1);
        }
        let all = result.of(&want.unit);
        let open = judge.role(want) == Some(Role::Open);
        if judge.role(want) == Some(Role::Ask) {
            numbers.to_ask = numbers.to_ask.saturating_add(1);
        }
        let counts = map
            .units
            .get(&want.unit.kind)
            .is_some_and(|unit| unit.counts);
        if open {
            numbers.open = numbers.open.saturating_add(1);
        } else if counts && judge.settled(all) {
            numbers.settled = numbers.settled.saturating_add(1);
        }
    }
    for unit in &result.order {
        if !judge.known.contains(unit) {
            let all = result.of(unit);
            let words = all.last().map(said).unwrap_or_default();
            judge.add(Kind::Extra, None, all, (String::new(), words));
            if all.len() > 1 {
                let words = format!("{} times", all.len());
                judge.add(Kind::Twice, None, all, (String::new(), words));
            }
        }
    }
    numbers.values = judge.values;
    let uncompared = judge.uncompared;
    let units: BTreeSet<&Unit> = uncompared.iter().map(|one| &one.unit).collect();
    numbers.uncompared = units.len();
    let mut differences = judge.out;
    differences.sort_by_key(|difference| difference.kind);
    for difference in &differences {
        let count = numbers.kinds.entry(difference.kind).or_default();
        *count = count.saturating_add(1);
    }
    let units = |test: fn(&Difference) -> bool| {
        let found = differences.iter().filter(|difference| test(difference));
        let units: BTreeSet<&Unit> = found.map(|difference| &difference.unit).collect();
        units.len()
    };
    numbers.silent = units(|difference| difference.silent);
    numbers.errors = units(|difference| difference.error);
    numbers.asked_needlessly = numbers.of(Kind::NeedlessQuestion);
    Ok(Comparison {
        numbers,
        differences,
        uncompared,
        other_rows_of_key,
        other_rows_of_result: result.other_rows,
    })
}
