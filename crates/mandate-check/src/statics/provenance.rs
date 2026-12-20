//! 0.8: where a value comes from, read through its whole type, and the two
//! rules of spec/assurance.md "Where a key and a template come from" that
//! the typing reads: the key of a critical write, and the texts whose type
//! does not say what they hold ([`Checker::hidden`]), which the walk of
//! `gates.rs` follows to a critical effect.

use std::collections::HashSet;

use mandate_ir::{DefKind, Definition, Expr, Language, Param, TypeExpr, TypeForm, Value, Variant};

use super::{Checker, Frame, Val};
use crate::ty::{
    Level, Ty, UNKNOWN, epistemic, fields_of, level_rank, show, weaker_level, with_level,
};

/// The level of a value whose type is named `name`, when the name says the
/// value is a model's output or an outside one.
fn named_level(name: &str) -> Option<Level> {
    match name {
        "Inferred" | "Decision" | "DecisionOutcome" => Some(Level::Inferred),
        "Untrusted" => Some(Level::Untrusted),
        _ => None,
    }
}

/// Whether `level` is a model's output or an outside value.
pub(crate) fn unverified_source(level: Level) -> bool {
    level_rank(level) > level_rank(Level::Plain)
}

impl<'a> Checker<'a> {
    /// The weakest level a value of type `ty` holds anywhere in it: in a
    /// type argument, a record's field, a variant's payload or a refinement,
    /// through the type definitions it names. What is in a `Verified` was
    /// verified with it.
    pub(crate) fn provenance(&mut self, ty: &Ty) -> Level {
        let mut level = Level::Plain;
        let mut types: Vec<&Ty> = vec![ty];
        while let Some(t) = types.pop() {
            match t {
                Ty::Unknown => {}
                Ty::Named(n) if n.name == "Verified" => {}
                Ty::Named(n) => {
                    let l = if self.is_own_decision(&n.name, n.args.is_empty()) {
                        None
                    } else {
                        named_level(&n.name)
                    };
                    let l = l.unwrap_or_else(|| self.def_level(&n.name));
                    level = weaker_level(level, l);
                    types.extend(n.args.iter());
                }
                Ty::Record { fields } => types.extend(fields.iter().map(|(_, f)| f)),
            }
        }
        level
    }

    /// [`Checker::provenance`] of the type definition `name`, read once.
    fn def_level(&mut self, name: &str) -> Level {
        if let Some(l) = self.def_levels.get(name) {
            return *l;
        }
        let mut level = Level::Plain;
        let mut seen: HashSet<&'a str> = HashSet::new();
        let mut parts: Vec<TypeExpr<'a>> = self.type_def_expr(name).into_iter().collect();
        while let Some(t) = parts.pop() {
            let part = |v: &'a Value| TypeExpr::of(v);
            match t.form() {
                Some(TypeForm::Ref) => {
                    let name = t.ref_name().unwrap_or_default();
                    if name == "Verified" {
                        continue;
                    }
                    parts.extend(t.args().unwrap_or_default().iter().filter_map(part));
                    let own = self.is_own_decision(name, t.args().unwrap_or_default().is_empty());
                    if let Some(l) = named_level(name).filter(|_| !own) {
                        level = weaker_level(level, l);
                    } else if seen.insert(name) {
                        parts.extend(self.type_def_expr(name));
                    }
                }
                Some(TypeForm::Record) => parts.extend(t.record().filter_map(|(_, v)| part(v))),
                Some(TypeForm::Union) => parts.extend(
                    t.union()
                        .iter()
                        .filter_map(Variant::of)
                        .flat_map(|v| v.fields().iter())
                        .filter_map(Param::of)
                        .filter_map(Param::type_expr),
                ),
                Some(TypeForm::Refine) => parts.extend(t.refine()),
                Some(TypeForm::Enum) | None => {}
            }
        }
        self.def_levels.insert(name.to_owned(), level);
        level
    }

    /// Whether the type `name`, written with no argument when `bare`, is the
    /// program's own `Decision` or `DecisionOutcome`. The built-in ones a
    /// run makes always have an argument, so none is taken for it; one given
    /// where the program's own is expected is kept ([`Checker::hides_items`]).
    /// `Inferred` and `Untrusted` are the built-in ones everywhere
    /// ([`epistemic`]).
    pub(crate) fn is_own_decision(&self, name: &str, bare: bool) -> bool {
        bare && matches!(name, "Decision" | "DecisionOutcome")
            && self.def_of(name, DefKind::Type).is_some()
    }

    fn type_def_expr(&self, name: &str) -> Option<TypeExpr<'a>> {
        self.def_of(name, DefKind::Type)
            .and_then(Definition::type_expr)
    }

    /// 0.8: the value made at `path` (a template, a `quote`, a list) holds `v`:
    /// when the type of `v` says it is a model's output or an outside value,
    /// which its own type does not, that is kept ([`Checker::hidden`]).
    #[inline(never)]
    pub(crate) fn hides(&mut self, v: &Val, path: &str) {
        if !self.at_least(Language::V0_8) || epistemic(&v.ty).level == Level::Verified {
            return;
        }
        let level = self.provenance(&v.ty);
        if unverified_source(level) {
            let kept = self.hidden.entry(path.to_owned()).or_insert(level);
            *kept = weaker_level(*kept, level);
        }
    }

    /// 0.8: the value at `path` is a count of what it is read from (the
    /// `length` of a list) and holds nothing of it: kept as [`Level::Plain`].
    pub(crate) fn counts(&mut self, path: &str) {
        if self.at_least(Language::V0_8) {
            self.hidden.entry(path.to_owned()).or_insert(Level::Plain);
        }
    }

    /// 0.8: the value made at `path`, of type `made`, holds `items` or is
    /// one of them (a list, an operator, a range, the arms of a `switch`, a
    /// value where another type is expected): an item known less well than
    /// that type says is kept as a text's value is ([`Checker::hides`]).
    #[inline(never)]
    pub(crate) fn hides_items(&mut self, items: &[&Val], made: &Ty, path: &str) {
        if !self.at_least(Language::V0_8) {
            return;
        }
        let said = level_rank(self.provenance(made));
        for x in items {
            if level_rank(self.provenance(&x.ty)) > said {
                self.hides(x, path);
            }
        }
    }

    /// [`Checker::join`] of `a` and `b`, the value of what stands at `path`,
    /// which holds what the joined type does not say of either.
    #[inline(never)]
    pub(crate) fn join_at(&mut self, a: &Val, b: &Val, path: &str) -> Val {
        let v = self.join(a, b);
        self.hides_items(&[a, b], &v.ty, path);
        v
    }

    /// The type of a part the checker sees no type for, of a value of type
    /// `whole`: unknown, and in 0.8 known as the weakest part of `whole` is.
    pub(crate) fn part_unseen(&mut self, whole: &Ty) -> Ty {
        if !self.at_least(Language::V0_8) {
            return UNKNOWN;
        }
        let level = self.provenance(whole);
        with_level(UNKNOWN, level, None)
    }

    /// The `idempotent_by` key of `name` (at `path`), a critical write when
    /// `critical`. In 0.8 a critical write's key is no model's output and no
    /// outside value (E0210): whoever chooses the key chooses whether the
    /// write is sent again.
    pub(crate) fn write_key(
        &mut self,
        key: Expr<'a>,
        frame: &mut Frame<'a>,
        path: &str,
        name: &str,
        critical: bool,
    ) {
        let v = self.expr(key, frame, path);
        if !critical || !self.at_least(Language::V0_8) {
            return;
        }
        let what = match self.provenance(&v.ty) {
            Level::Inferred => "a model's output",
            Level::Untrusted => "a value from outside",
            Level::Plain | Level::Verified => return,
        };
        self.report(
            "E0210",
            format!(
                "The idempotent_by key of {name} is {}, {what}: whoever chooses the key decides whether the write is sent again. Make the key from the workflow's inputs, or verify the value first.",
                show(&v.ty)
            ),
            path,
            None,
        );
    }

    /// Whether a critical effect's parameter of type `t` takes a model's
    /// output or an outside value: anywhere in it in 0.8, at its top before.
    pub(crate) fn takes_unverified(&mut self, t: &Ty) -> bool {
        unverified_source(if self.at_least(Language::V0_8) {
            self.provenance(t)
        } else {
            epistemic(t).level
        })
    }

    /// The argument `v` (at `path`) of the effect `name`, whose parameter is
    /// of type `expected`. In 0.8 a critical effect's parameter that takes
    /// anything takes no model's output (E0210) and no outside value (E0211),
    /// as a typed one takes neither; nor does one whose type says it holds
    /// either, which only the check of the effect's own module reports.
    pub(crate) fn untyped_arg(&mut self, v: &Val, expected: &Ty, name: &str, path: &str) {
        if !self.at_least(Language::V0_8) || !self.is_critical_effect(name) {
            return;
        }
        let owner = name.split_once('.').map_or(name, |(c, _)| c);
        if !matches!(expected, Ty::Unknown)
            && (self.is_own(owner) || !self.takes_unverified(expected))
        {
            return;
        }
        let level = self.provenance(&v.ty);
        let (code, what) = match level {
            Level::Inferred => ("E0210", "a model's output"),
            Level::Untrusted => ("E0211", "a value from outside"),
            Level::Plain | Level::Verified => return,
        };
        let (field, way) = match self.field_at(&v.ty, level) {
            Some((field, ty)) => (
                format!(", whose field {field} is {}", show(&ty)),
                "Give it the plain field it needs instead of the whole value, or verify the whole value first.",
            ),
            None => (String::new(), "Verify the value first."),
        };
        self.report(
            code,
            format!(
                "An argument of {name} is {}{field}, {what}: a critical effect takes only verified values. {way}",
                show(&v.ty)
            ),
            path,
            None,
        );
    }

    /// The nearest field of a value of type `ty` whose own type is one of
    /// `level`, by its names from the value (`body.text`), and that type;
    /// `None` when no field of a record it is made of is the reason.
    fn field_at(&self, ty: &Ty, level: Level) -> Option<(String, Ty)> {
        const MOST: usize = 256;
        let mut queue: Vec<(String, Ty)> = vec![(String::new(), ty.clone())];
        let mut next = 0;
        while let Some((at, t)) = queue.get(next).cloned() {
            next = next.saturating_add(1);
            if next > MOST {
                return None;
            }
            if let Ty::Named(n) = &t {
                if n.name == "Verified" {
                    continue;
                }
                if !self.is_own_decision(&n.name, n.args.is_empty())
                    && named_level(&n.name) == Some(level)
                {
                    return (!at.is_empty()).then_some((at, t));
                }
            }
            match fields_of(&t, self) {
                Some(fields) => queue.extend(fields.into_iter().map(|(name, f)| {
                    let at = if at.is_empty() {
                        name
                    } else {
                        format!("{at}.{name}")
                    };
                    (at, f)
                })),
                None => {
                    if let Ty::Named(n) = &t {
                        queue.extend(n.args.iter().map(|a| (at.clone(), a.clone())));
                    }
                }
            }
        }
        None
    }
}
