//! 0.8: where a value comes from, read through its whole type, and the key
//! of a critical write (spec/assurance.md "Where a key and a template come
//! from").

use mandate_ir::{DefKind, Definition, Expr, Param, TypeExpr, TypeForm, Value, Variant};

use super::{Checker, Frame};
use crate::ty::{Level, Ty, show, weaker_level};

/// The type names that say a value is a model's output or an outside one.
fn named_level(name: &str) -> Option<Level> {
    match name {
        "Inferred" | "Decision" | "DecisionOutcome" => Some(Level::Inferred),
        "Untrusted" => Some(Level::Untrusted),
        _ => None,
    }
}

impl<'a> Checker<'a> {
    /// The weakest level a value of type `ty` holds anywhere in it: in a
    /// type argument, a record's field, a variant's payload or a refinement,
    /// through the type definitions it names (each once).
    pub(crate) fn provenance(&self, ty: &Ty) -> Level {
        let mut level = Level::Plain;
        let mut names: Vec<String> = Vec::new();
        let mut types: Vec<&Ty> = vec![ty];
        while let Some(t) = types.pop() {
            match t {
                Ty::Unknown => {}
                Ty::Named(n) => {
                    names.push(n.name.clone());
                    types.extend(n.args.iter());
                }
                Ty::Record { fields } => types.extend(fields.iter().map(|(_, f)| f)),
            }
        }
        let mut seen: Vec<String> = Vec::new();
        while let Some(name) = names.pop() {
            if let Some(l) = named_level(&name) {
                level = weaker_level(level, l);
                continue;
            }
            if seen.contains(&name) {
                continue;
            }
            let mut parts: Vec<TypeExpr<'_>> = self
                .def_of(&name, DefKind::Type)
                .and_then(Definition::type_expr)
                .into_iter()
                .collect();
            seen.push(name);
            while let Some(t) = parts.pop() {
                let part = |v: &'a Value| TypeExpr::of(v);
                match t.form() {
                    Some(TypeForm::Ref) => {
                        names.extend(t.ref_name().map(str::to_owned));
                        parts.extend(t.args().unwrap_or_default().iter().filter_map(part));
                    }
                    Some(TypeForm::Record) => {
                        parts.extend(t.record().filter_map(|(_, v)| part(v)));
                    }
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
        }
        level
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
        if !critical || !self.at_least(mandate_ir::Language::V0_8) {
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
}
