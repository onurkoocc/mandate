//! The program as typed data, one type for each node of
//! `spec/v1/ir.schema.json`.
#![allow(
    missing_docs,
    reason = "the names are those of the schema, which describes them"
)]

use std::collections::BTreeMap;

/// A byte offset into the text or the IR that was read. It is no part of the
/// program: two positions are always equal.
#[derive(Clone, Copy, Debug, Default)]
pub struct At(pub u32);

impl PartialEq for At {
    fn eq(&self, _: &At) -> bool {
        true
    }
}

impl Eq for At {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Program {
    pub module: String,
    pub version: String,
    pub features: Vec<Feature>,
    pub uses: Vec<Use>,
    pub defs: BTreeMap<String, Definition>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Feature {
    Approve,
    Ask,
    Infer,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Use {
    pub at: At,
    pub from: String,
    pub names: Vec<Named>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Named {
    pub at: At,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Definition {
    pub at: At,
    pub kind: DefinitionKind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DefinitionKind {
    Role {
        label: String,
    },
    Input {
        place: Place,
        label: String,
        class: Class,
    },
    Output {
        label: String,
    },
    Record {
        fields: Vec<Field>,
    },
    Enum {
        values: Vec<EnumValue>,
    },
    Const {
        ty: Type,
        value: Expr,
    },
    Contract {
        params: Vec<Param>,
        accept: Vec<Criterion>,
    },
    Fn {
        params: Vec<Param>,
        returns: Type,
        body: Body,
    },
    Workflow(Workflow),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    File,
    Folder,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Class {
    Public,
    Internal,
    Confidential,
    Restricted,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Field {
    pub at: At,
    pub name: String,
    pub ty: Type,
    pub label: Option<String>,
    /// The other names of the column (IR-120).
    pub other_labels: Vec<String>,
    pub currency_label: Option<String>,
    pub other_currency_labels: Vec<String>,
    pub condition: Option<Expr>,
}

impl Field {
    /// The first name of the column, under which it is written and shown.
    #[must_use]
    pub fn header(&self) -> &str {
        self.label.as_deref().unwrap_or(&self.name)
    }

    /// Every name that the column may have in a file, the first one first.
    pub fn headers(&self) -> impl Iterator<Item = &str> {
        std::iter::once(self.header()).chain(self.other_labels.iter().map(String::as_str))
    }

    /// The same for the column of the currency; nothing when there is none.
    pub fn currency_headers(&self) -> impl Iterator<Item = &str> {
        let others = self.other_currency_labels.iter().map(String::as_str);
        self.currency_label.as_deref().into_iter().chain(others)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnumValue {
    pub at: At,
    pub name: String,
    pub label: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Param {
    pub at: At,
    pub name: String,
    pub ty: Type,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Criterion {
    pub at: At,
    pub name: String,
    pub label: String,
    pub by: Method,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Method {
    Static { test: Expr },
    Human { role: Named },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Workflow {
    pub params: Vec<Param>,
    pub returns: Type,
    pub owner: Named,
    pub caps: Vec<Capability>,
    pub budget: Budget,
    pub body: Body,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Capability {
    pub at: At,
    pub kind: CapabilityKind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CapabilityKind {
    Read { place: String },
    WriteNew { place: String },
    Infer { max_class: Class },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Budget {
    pub at: At,
    pub time_minutes: u64,
    pub tokens: Option<u64>,
    pub spend: Option<Spend>,
    pub asks: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Spend {
    pub amount: String,
    pub currency: String,
}

/// `currency` and `args` are as written; whether the type takes them is
/// checked with the program.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Type {
    pub at: At,
    pub name: String,
    pub currency: Option<String>,
    pub args: Vec<Type>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Body {
    pub steps: Vec<Step>,
    pub result: Box<Expr>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    pub at: At,
    pub kind: StepKind,
}

/// The value of `Verify` is an [`ExprKind::Verify`], that of `Write` an
/// [`ExprKind::Call`], and the reason of `StopIf` a text or a template.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StepKind {
    Let { name: String, value: Expr },
    Verify { value: Expr },
    Write { value: Expr },
    Ignore { value: Expr, reason: String },
    StopIf { cond: Expr, reason: Expr },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Expr {
    pub at: At,
    pub kind: ExprKind,
}

/// The last five kinds stand only as an argument of a call; the reader
/// accepts them nowhere else.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExprKind {
    Bool(bool),
    Int(u64),
    Dec(String),
    Text(String),
    Money {
        amount: String,
        currency: String,
    },
    Date(String),
    Month(String),
    Currency(String),
    Template(Vec<Part>),
    None,
    Some(Box<Expr>),
    Enum {
        ty: String,
        value: String,
    },
    Name(String),
    List(Vec<Expr>),
    Record {
        ty: Option<String>,
        fields: Vec<RecordItem>,
    },
    Field {
        of: Box<Expr>,
        name: String,
    },
    Unary {
        op: UnaryOp,
        value: Box<Expr>,
    },
    Binary {
        op: BinaryOp,
        left: Box<Expr>,
        right: Box<Expr>,
    },
    If {
        cond: Box<Expr>,
        then: Body,
        otherwise: Body,
    },
    Switch {
        on: Box<Expr>,
        arms: Vec<Arm>,
    },
    Stop {
        reason: Box<Expr>,
    },
    Verify {
        value: Box<Expr>,
        against: String,
        args: Vec<Expr>,
    },
    Call {
        name: String,
        args: Vec<Expr>,
        named: BTreeMap<String, Expr>,
    },
    Lambda {
        params: Vec<Named>,
        body: Box<Expr>,
    },
    Type(Type),
    Contract(String),
    Rounding(Rounding),
    Side(Side),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Part {
    Text(String),
    Expr(Expr),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RecordItem {
    Field { at: At, name: String, value: Expr },
    Spread(Expr),
}

/// `case` is `Some`, `None` or the name of an enum value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Arm {
    pub at: At,
    pub case: String,
    pub bind: Option<Named>,
    pub value: Expr,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnaryOp {
    Minus,
    Not,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BinaryOp {
    Add,
    Subtract,
    Multiply,
    Equal,
    NotEqual,
    Less,
    LessOrEqual,
    Greater,
    GreaterOrEqual,
    In,
    And,
    Or,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rounding {
    Down,
    HalfEven,
    HalfUp,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
}
