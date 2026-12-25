use mandate_lang::ir::{Body, Expr, ExprKind, Part, RecordItem, Step, StepKind};

/// Calls `see` with every expression under `expr`, itself first.
pub(crate) fn expr<'p>(expr: &'p Expr, see: &mut dyn FnMut(&'p Expr)) {
    see(expr);
    let mut inner = |inner: &'p Expr| self::expr(inner, see);
    match &expr.kind {
        ExprKind::Template(parts) => {
            for part in parts {
                if let Part::Expr(e) = part {
                    inner(e);
                }
            }
        }
        ExprKind::Some(e) | ExprKind::Stop { reason: e } => inner(e),
        ExprKind::List(items) => items.iter().for_each(inner),
        ExprKind::Record { fields, .. } => {
            for item in fields {
                match item {
                    RecordItem::Field { value, .. } => inner(value),
                    RecordItem::Spread(e) => inner(e),
                }
            }
        }
        ExprKind::Field { of, .. } => inner(of),
        ExprKind::Unary { value, .. } => inner(value),
        ExprKind::Binary { left, right, .. } => {
            inner(left);
            inner(right);
        }
        ExprKind::If {
            cond,
            then,
            otherwise,
        } => {
            inner(cond);
            body(then, see);
            body(otherwise, see);
        }
        ExprKind::Switch { on, arms } => {
            inner(on);
            arms.iter().for_each(|arm| inner(&arm.value));
        }
        ExprKind::Verify { args, .. } => args.iter().for_each(inner),
        ExprKind::Call { args, named, .. } => {
            args.iter().for_each(&mut inner);
            named.values().for_each(inner);
        }
        ExprKind::Lambda { body, .. } => inner(body),
        ExprKind::Bool(_)
        | ExprKind::Int(_)
        | ExprKind::Dec(_)
        | ExprKind::Text(_)
        | ExprKind::Money { .. }
        | ExprKind::Date(_)
        | ExprKind::Month(_)
        | ExprKind::Currency(_)
        | ExprKind::None
        | ExprKind::Enum { .. }
        | ExprKind::Name(_)
        | ExprKind::Type(_)
        | ExprKind::Contract(_)
        | ExprKind::Rounding(_)
        | ExprKind::Side(_) => {}
    }
}

pub(crate) fn body<'p>(body: &'p Body, see: &mut dyn FnMut(&'p Expr)) {
    for step in &body.steps {
        let (first, second) = parts(step);
        expr(first, see);
        if let Some(second) = second {
            expr(second, see);
        }
    }
    expr(&body.result, see);
}

/// Calls `see` with every step under `of`, also those of inner bodies.
pub(crate) fn steps<'p>(of: &'p Body, see: &mut dyn FnMut(&'p Step)) {
    of.steps.iter().for_each(&mut *see);
    let mut inner: Vec<&'p Body> = Vec::new();
    body(of, &mut |e| {
        if let ExprKind::If {
            then, otherwise, ..
        } = &e.kind
        {
            inner.extend([then, otherwise]);
        }
    });
    for body in inner {
        body.steps.iter().for_each(&mut *see);
    }
}

fn parts(step: &Step) -> (&Expr, Option<&Expr>) {
    match &step.kind {
        StepKind::Let { value, .. }
        | StepKind::Verify { value }
        | StepKind::Write { value }
        | StepKind::Ignore { value, .. } => (value, None),
        StepKind::StopIf { cond, reason } => (cond, Some(reason)),
    }
}
