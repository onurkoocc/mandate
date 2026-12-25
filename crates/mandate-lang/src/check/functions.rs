#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Want {
    Value,
    /// A function value of so many parameters.
    Lambda(usize),
    /// A sort key: a function value or `desc` of one.
    Key,
    Rounding,
    Side,
    Currency,
    Text,
    Type,
    Answer,
    Count,
    /// A contract of so many parameters, none of whose criteria asks.
    Contract(usize),
    Role,
    Input,
    Output,
    Sheets,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    None,
    Ask,
    Infer,
    Read,
    Write,
}

#[derive(Debug)]
pub struct Function {
    pub name: &'static str,
    pub args: &'static [Want],
    /// The last of `args` may be left out.
    pub open_ended: bool,
    /// The kind of every further positional argument.
    pub rest: Option<Want>,
    pub named: &'static [(&'static str, Want)],
    pub optional: &'static [(&'static str, Want)],
    /// The sets of its result (IR-62).
    pub sets: &'static [&'static str],
    pub effect: Effect,
}

impl Function {
    const fn new(name: &'static str, args: &'static [Want]) -> Function {
        Function {
            name,
            args,
            open_ended: false,
            rest: None,
            named: &[],
            optional: &[],
            sets: &[],
            effect: Effect::None,
        }
    }

    const fn open_ended(mut self) -> Function {
        self.open_ended = true;
        self
    }

    const fn named(mut self, named: &'static [(&'static str, Want)]) -> Function {
        self.named = named;
        self
    }

    const fn optional(mut self, optional: &'static [(&'static str, Want)]) -> Function {
        self.optional = optional;
        self
    }

    const fn sets(mut self, sets: &'static [&'static str]) -> Function {
        self.sets = sets;
        self
    }

    const fn effect(mut self, effect: Effect) -> Function {
        self.effect = effect;
        self
    }

    const fn rest(mut self, rest: Want) -> Function {
        self.rest = Some(rest);
        self
    }

    /// How many positional arguments a call has at least.
    pub fn least(&self) -> usize {
        self.args.len().saturating_sub(usize::from(self.open_ended))
    }

    pub fn wants(&self, name: &str) -> Option<Want> {
        self.named
            .iter()
            .chain(self.optional)
            .find(|(n, _)| *n == name)
            .map(|(_, want)| *want)
    }
}

use Want::{Lambda, Value};

const ROWS: &[&str] = &["rows", "rejected"];

static FUNCTIONS: &[Function] = &[
    Function::new("portion", &[Value, Value, Value, Want::Rounding]),
    Function::new("ratio", &[Value, Value, Value, Want::Rounding]),
    Function::new("round", &[Value, Value, Want::Rounding]),
    Function::new("convert", &[Value, Value, Want::Currency, Want::Rounding]),
    Function::new("currency", &[Value]),
    Function::new("abs", &[Value]),
    Function::new("month_of", &[Value]),
    Function::new("first_day", &[Value]),
    Function::new("last_day", &[Value]),
    Function::new("trim", &[Value]),
    Function::new("upper", &[Value]),
    Function::new("lower", &[Value]),
    Function::new("lower_en", &[Value]),
    Function::new("normalize", &[Value]),
    Function::new("digits", &[Value]),
    Function::new("len", &[Value]),
    Function::new("is_some", &[Value]),
    Function::new("is_none", &[Value]),
    Function::new("div", &[Value, Value]),
    Function::new("mod", &[Value, Value]),
    Function::new("add_days", &[Value, Value]),
    Function::new("days_between", &[Value, Value]),
    Function::new("add_months", &[Value, Value]),
    Function::new("contains", &[Value, Value]),
    Function::new("starts_with", &[Value, Value]),
    Function::new("join", &[Value, Value]),
    Function::new("mentions", &[Value, Value]),
    Function::new("or_else", &[Value, Value]),
    Function::new("must", &[Value, Value]),
    Function::new("workdays", &[Value, Value, Value]),
    Function::new("slice", &[Value, Value, Value]),
    Function::new("replace", &[Value, Value, Value]),
    Function::new("ask", &[])
        .named(&[
            ("answer", Want::Answer),
            ("question", Value),
            ("role", Want::Role),
        ])
        .effect(Effect::Ask),
    Function::new("filter", &[Value, Lambda(1)]),
    Function::new("select", &[Value, Lambda(1)]),
    Function::new("sort", &[Value, Want::Key]).rest(Want::Key),
    Function::new("desc", &[Lambda(1)]),
    Function::new("group", &[Value]).named(&[("as", Lambda(2)), ("by", Lambda(1))]),
    Function::new("unique", &[Value])
        .named(&[("by", Lambda(1))])
        .sets(&["kept", "repeated"]),
    Function::new("sum", &[Value, Lambda(1)]),
    Function::new("min", &[Value, Lambda(1)]),
    Function::new("max", &[Value, Lambda(1)]),
    Function::new("any", &[Value, Lambda(1)]),
    Function::new("all", &[Value, Lambda(1)]),
    Function::new("first", &[Value]),
    Function::new("match_exact", &[Value, Value])
        .named(&[("left_key", Lambda(1)), ("right_key", Lambda(1))])
        .optional(&[("accept", Want::Contract(2)), ("many", Want::Side)])
        .sets(&["matched", "only_left", "only_right", "ambiguous"]),
    Function::new("check", &[Value, Want::Contract(1)]).sets(&["accepted", "open"]),
    Function::new("ask_each", &[Value])
        .named(&[
            ("answer", Want::Answer),
            ("max", Want::Count),
            ("question", Lambda(1)),
            ("role", Want::Role),
        ])
        .effect(Effect::Ask),
    Function::new("infer_each", &[Value])
        .named(&[
            ("as", Want::Type),
            ("give", Lambda(1)),
            ("prompt", Want::Text),
        ])
        .sets(&["done", "failed"])
        .effect(Effect::Infer),
    Function::new("read_sheet", &[Want::Input, Want::Text])
        .open_ended()
        .named(&[("as", Want::Type)])
        .sets(ROWS)
        .effect(Effect::Read),
    Function::new("read_csv", &[Want::Input])
        .named(&[("as", Want::Type)])
        .sets(ROWS)
        .effect(Effect::Read),
    Function::new("read_efatura", &[Want::Input])
        .named(&[("currency", Want::Currency)])
        .sets(ROWS)
        .effect(Effect::Read),
    Function::new("read_text_folder", &[Want::Input])
        .sets(ROWS)
        .effect(Effect::Read),
    Function::new("sheet", &[Value, Value]),
    Function::new("write_new_workbook", &[Want::Output, Value, Want::Sheets]).effect(Effect::Write),
    Function::new("write_new_csv", &[Want::Output, Value, Value]).effect(Effect::Write),
    Function::new("valid_iban", &[Value]),
    Function::new("valid_tckn", &[Value]),
    Function::new("valid_vkn", &[Value]),
];

pub fn function(name: &str) -> Option<&'static Function> {
    FUNCTIONS.iter().find(|f| f.name == name)
}
