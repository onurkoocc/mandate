use mandate_runtime::{Currency, Date, Dec, Enum, Money, Origin, Record, Sources, Value};

use crate::in_words::is_amount;
use crate::reason::cut;
use crate::xml::{Event, Reader, local, text};
use crate::{About, FileFault, FolderFile, Limits, Line, NoteKind, Read, Reason};

const UBL: &str = "urn:oasis:names:specification:ubl:schema:xsd:";
const SALES: &[&str] = &[
    "SATIS",
    "TEVKIFAT",
    "ISTISNA",
    "OZELMATRAH",
    "IHRACKAYITLI",
    "SGK",
    "KOMISYONCU",
    "HKSSATIS",
    "HKSKOMISYONCU",
    "KONAKLAMAVERGISI",
    "SARJ",
    "SARJANLIK",
    "TEKNOLOJIDESTEK",
    "YTBSATIS",
    "YTBISTISNA",
    "YTBTEVKIFAT",
];
const REFUNDS: &[&str] = &["IADE", "TEVKIFATIADE", "YTBIADE", "YTBTEVKIFATIADE"];
const VAT: &str = "0015";

#[derive(Default)]
struct Node {
    /// The name with the short form of its UBL schema: `cbc:ID`.
    name: String,
    currency: Option<String>,
    scheme: Option<String>,
    text: String,
    children: Vec<Node>,
}

impl Node {
    fn all<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Node> {
        self.children.iter().filter(move |node| node.name == name)
    }

    /// The only child of that name.
    fn one(&self, name: &str) -> Result<Option<&Node>, Reason> {
        let mut found = self.children.iter().filter(|node| node.name == name);
        let first = found.next();
        match found.next() {
            Some(_) => Err(Reason::new("element_twice", None, name)),
            None => Ok(first),
        }
    }

    fn need(&self, name: &str) -> Result<&Node, Reason> {
        self.one(name)?.ok_or_else(|| missing(name))
    }

    fn text(&self, name: &str) -> Result<&str, Reason> {
        let text = self.need(name)?.text.trim();
        if text.is_empty() {
            return Err(missing(name));
        }
        Ok(text)
    }
}

fn missing(name: &str) -> Reason {
    Reason::new("missing_element", None, name)
}

/// The element's name by its schema, whatever prefix the file gives it.
fn known(name: &str, spaces: &[(String, String)]) -> String {
    let (prefix, local) = name.split_once(':').unwrap_or(("", name));
    let space = spaces
        .iter()
        .rev()
        .find(|(other, _)| other == prefix)
        .map_or("", |(_, space)| space.as_str());
    match space.strip_prefix(UBL) {
        Some("CommonBasicComponents-2") => format!("cbc:{local}"),
        Some("CommonAggregateComponents-2") => format!("cac:{local}"),
        Some("Invoice-2") => local.to_owned(),
        _ if space.is_empty() && prefix.is_empty() => local.to_owned(),
        _ => format!("other:{local}"),
    }
}

fn tree(bytes: &[u8], limits: &Limits) -> Result<Node, FileFault> {
    let mut reader = Reader::new(text(bytes)?, limits.depth);
    let mut spaces: Vec<(String, String)> = Vec::new();
    let mut open: Vec<(Node, usize)> = Vec::new();
    let mut count = 0_usize;
    let mut root = None;
    while let Some(event) = reader.next()? {
        match event {
            Event::Open(element) => {
                count = count.saturating_add(1);
                if count > limits.cells {
                    return Err(FileFault::too_large(format!("{count} elements")));
                }
                let before = spaces.len();
                for (key, value) in &element.attrs {
                    if *key == "xmlns" {
                        spaces.push((String::new(), value.to_string()));
                    } else if let Some(prefix) = key.strip_prefix("xmlns:") {
                        spaces.push((prefix.to_owned(), value.to_string()));
                    }
                }
                let attr = |name: &str| element.attr(name).map(str::to_owned);
                let node = Node {
                    name: known(element.name, &spaces),
                    currency: attr("currencyID"),
                    scheme: attr("schemeID"),
                    ..Node::default()
                };
                open.push((node, before));
            }
            Event::Text(text) => {
                if let Some((node, _)) = open.last_mut() {
                    node.text.push_str(&text);
                }
            }
            Event::Close => {
                let Some((node, before)) = open.pop() else {
                    continue;
                };
                spaces.truncate(before);
                match open.last_mut() {
                    Some((parent, _)) => parent.children.push(node),
                    None => root = Some(node),
                }
            }
        }
    }
    root.ok_or_else(|| FileFault::damaged("no element"))
}

struct Amounts {
    currency: Currency,
}

impl Amounts {
    fn read(&self, node: &Node) -> Result<Dec, Reason> {
        let currency = node.currency.as_deref().unwrap_or_default();
        if currency != self.currency.code() {
            return Err(Reason::new("currency_differs", Some(&node.name), currency));
        }
        let written = node.text.trim();
        let amount = Dec::from_outside(written)
            .map_err(|_| Reason::new("number_form", Some(&node.name), written))?;
        if amount.is_negative() {
            return Err(Reason::new("amount_negative", Some(&node.name), written));
        }
        Ok(amount)
    }

    fn need(&self, of: &Node, name: &str) -> Result<Dec, Reason> {
        self.read(of.need(name)?)
    }

    fn or_zero(&self, of: &Node, name: &str) -> Result<Dec, Reason> {
        of.one(name)?.map_or(Ok(Dec::ZERO), |node| self.read(node))
    }

    fn money(&self, name: &str, amount: Dec) -> Result<Value, Reason> {
        Money::new(amount, self.currency)
            .map(Value::Money)
            .map_err(|_| Reason::new("amount_finer", Some(name), &amount.to_string()))
    }
}

fn plus(a: Dec, b: Dec) -> Result<Dec, Reason> {
    a.plus(b)
        .map_err(|_| Reason::new("number_range", None, &a.to_string()))
}

fn minus(a: Dec, b: Dec) -> Result<Dec, Reason> {
    plus(a, b.negated())
}

fn agree(name: &str, a: Dec, b: Dec) -> Result<(), Reason> {
    if a == b {
        return Ok(());
    }
    Err(Reason::new(
        "totals_differ",
        Some(name),
        &format!("{a}, {b}"),
    ))
}

const SELLER: &str = "cac:AccountingSupplierParty";
const BUYER: &str = "cac:AccountingCustomerParty";

/// The tax number and the name of a party.
fn party(root: &Node, side: &str) -> Result<(String, String), Reason> {
    let party = root.need(side)?.need("cac:Party")?;
    let mut ids = party
        .all("cac:PartyIdentification")
        .flat_map(|node| node.all("cbc:ID"))
        .filter(|id| matches!(id.scheme.as_deref(), Some("VKN" | "TCKN")));
    let id = ids
        .next()
        .ok_or_else(|| Reason::new("missing_element", Some(side), "VKN"))?;
    if ids.next().is_some() {
        return Err(Reason::new("element_twice", Some(side), "VKN"));
    }
    let number = id.text.trim();
    let length = if id.scheme.as_deref() == Some("VKN") {
        10
    } else {
        11
    };
    if number.len() != length || !number.bytes().all(|b| b.is_ascii_digit()) {
        return Err(Reason::new("tax_number_form", Some(side), number));
    }
    let name = match party.one("cac:PartyName")? {
        Some(name) => name.text("cbc:Name")?.to_owned(),
        None => {
            let person = party.need("cac:Person")?;
            let first = person.text("cbc:FirstName")?;
            format!("{first} {}", person.text("cbc:FamilyName")?)
        }
    };
    Ok((number.to_owned(), name))
}

/// The number of the invoice that no other one has, in small letters.
fn ettn(root: &Node) -> Result<String, Reason> {
    let written = root.text("cbc:UUID")?;
    let groups: Vec<&str> = written.split('-').collect();
    let hex = |group: &&str| group.bytes().all(|b| b.is_ascii_hexdigit());
    let lengths = groups.iter().map(|group| group.len());
    if !lengths.eq([8, 4, 4, 4, 12]) || !groups.iter().all(hex) {
        return Err(Reason::new("ettn_form", None, written));
    }
    Ok(written.to_ascii_lowercase())
}

struct Taxes {
    all: Dec,
    vat: Dec,
    named: bool,
}

/// Whether a part of a tax is waived: a tax that is worked out and that nobody
/// pays has the place -1 in the calculation.
fn is_waived(part: &Node) -> Result<bool, Reason> {
    let Some(place) = part.one("cbc:CalculationSequenceNumeric")? else {
        return Ok(false);
    };
    let place = Dec::from_outside(place.text.trim())
        .map_err(|_| Reason::new("number_form", Some(&place.name), &place.text))?;
    Ok(place == Dec::from_outside("-1").unwrap_or(Dec::ZERO))
}

/// The taxes of the invoice before anything is withheld. The only
/// `cac:TaxTotal` may leave out what is withheld, while its parts do not.
fn taxes(root: &Node, amounts: &Amounts, withheld: Dec) -> Result<Taxes, Reason> {
    let mut out = Taxes {
        all: Dec::ZERO,
        vat: Dec::ZERO,
        named: true,
    };
    let mut groups = 0_usize;
    for total in root.all("cac:TaxTotal") {
        groups = groups.saturating_add(1);
        let whole = amounts.need(total, "cbc:TaxAmount")?;
        let mut parts = Dec::ZERO;
        let mut any = false;
        for part in total.all("cac:TaxSubtotal") {
            any = true;
            let amount = amounts.need(part, "cbc:TaxAmount")?;
            if is_waived(part)? {
                continue;
            }
            parts = plus(parts, amount)?;
            let scheme = part.need("cac:TaxCategory")?.need("cac:TaxScheme")?;
            if scheme.text("cbc:TaxTypeCode")? == VAT {
                out.vat = plus(out.vat, amount)?;
            }
        }
        if any {
            if root.all("cac:TaxTotal").count() > 1 || plus(whole, withheld)? != parts {
                agree("cac:TaxTotal", whole, parts)?;
            }
            out.all = plus(out.all, parts)?;
        } else {
            out.all = plus(out.all, whole)?;
            out.vat = plus(out.vat, whole)?;
            out.named = false;
        }
    }
    if groups == 0 {
        return Err(missing("cac:TaxTotal"));
    }
    if !out.named && groups > 1 {
        return Err(missing("cac:TaxSubtotal"));
    }
    Ok(out)
}

struct Invoice {
    fields: Record,
    notes: Vec<NoteKind>,
}

const REMARKS: &[&str] = &["cbc:Note", "cbc:PaymentNote", "cbc:InstructionNote"];

fn remarks_of(node: &Node, found: &mut Vec<String>) {
    let text = node.text.trim();
    if REMARKS.contains(&node.name.as_str()) && !text.is_empty() {
        found.push(text.to_owned());
    }
    for child in &node.children {
        remarks_of(child, found);
    }
}

fn accounts(root: &Node) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for means in root.all("cac:PaymentMeans") {
        for account in means.all("cac:PayeeFinancialAccount") {
            for id in account.all("cbc:ID") {
                let id: String = id.text.split_whitespace().collect();
                if !id.is_empty() && !found.contains(&id) {
                    found.push(id);
                }
            }
        }
    }
    found
}

fn account(all: &[String]) -> Value {
    let whole = (!all.is_empty()).then(|| Box::new(Value::Text(all.join(", "))));
    Value::Option(whole)
}

/// No basic element has another one inside it: its text would not be all that
/// the file says there.
fn whole(node: &Node) -> Result<(), Reason> {
    if node.name.starts_with("cbc:")
        && let Some(child) = node.children.first()
    {
        let child = local(&child.name);
        return Err(Reason::new("element_inside", Some(&node.name), child));
    }
    node.children.iter().try_for_each(whole)
}

/// What the invoice says is withheld. A line that withholds while the invoice
/// gives no sum leaves the sum unknown.
fn withheld(root: &Node, amounts: &Amounts) -> Result<Dec, Reason> {
    const TOTAL: &str = "cac:WithholdingTaxTotal";
    let mut sum = Dec::ZERO;
    let mut any = false;
    for total in root.all(TOTAL) {
        any = true;
        sum = plus(sum, amounts.need(total, "cbc:TaxAmount")?)?;
    }
    if !any {
        let lines = root.all("cac:InvoiceLine");
        for total in lines.flat_map(|line| line.all(TOTAL)) {
            if amounts.need(total, "cbc:TaxAmount")? != Dec::ZERO {
                return Err(missing(TOTAL));
            }
        }
    }
    Ok(sum)
}

fn invoice(root: &Node, currency: Currency) -> Result<Invoice, Reason> {
    whole(root)?;
    let given = root.text("cbc:DocumentCurrencyCode")?;
    if given != currency.code() {
        return Err(Reason::new("currency_differs", None, given));
    }
    let number = root.text("cbc:ID")?;
    let kind = root.text("cbc:InvoiceTypeCode")?;
    let kind = if SALES.contains(&kind) {
        "sale"
    } else if REFUNDS.contains(&kind) {
        "refund"
    } else {
        return Err(Reason::new("invoice_type", None, kind));
    };
    let day = root.text("cbc:IssueDate")?;
    let date = Date::parse(day).map_err(|_| Reason::new("date_form", None, day))?;
    let (seller_vkn, seller_name) = party(root, SELLER)?;
    let (buyer_vkn, buyer_name) = party(root, BUYER)?;
    let ettn = ettn(root)?;
    let amounts = Amounts { currency };
    let totals = root.need("cac:LegalMonetaryTotal")?;
    let net = amounts.need(totals, "cbc:TaxExclusiveAmount")?;
    let with_taxes = amounts.need(totals, "cbc:TaxInclusiveAmount")?;
    let withheld = withheld(root, &amounts)?;
    let taxes = taxes(root, &amounts, withheld)?;
    agree("cbc:TaxInclusiveAmount", with_taxes, plus(net, taxes.all)?)?;
    lines(root, totals, &amounts, net)?;
    let to_pay = minus(with_taxes, withheld)?;
    let to_pay = minus(to_pay, amounts.or_zero(totals, "cbc:PrepaidAmount")?)?;
    let total = match totals.one("cbc:PayableAmount")? {
        Some(node) => {
            let payable = amounts.read(node)?;
            let rounding = match totals.one("cbc:PayableRoundingAmount")? {
                Some(node) => Dec::from_outside(node.text.trim())
                    .map_err(|_| Reason::new("number_form", Some(&node.name), &node.text))?,
                None => Dec::ZERO,
            };
            agree("cbc:PayableAmount", payable, plus(to_pay, rounding)?)?;
            payable
        }
        None if to_pay == with_taxes => with_taxes,
        None => return Err(missing("cbc:PayableAmount")),
    };
    let mut notes = Vec::new();
    if total != with_taxes {
        notes.push(NoteKind::PayableDiffers);
    }
    if !taxes.named {
        notes.push(NoteKind::TaxNotNamed);
    }
    let mut remarks = Vec::new();
    remarks_of(root, &mut remarks);
    let found = remarks.len();
    remarks.retain(|remark| !is_amount(remark, total, currency));
    if remarks.len() < found {
        notes.push(NoteKind::AmountInWords);
    }
    if !remarks.is_empty() {
        notes.push(NoteKind::Remark);
    }
    let kind = Enum::new("InvoiceKind", kind).map_err(|_| missing("cbc:InvoiceTypeCode"))?;
    let fields = [
        ("invoice_no", Value::Text(number.to_owned())),
        ("kind", Value::Enum(kind)),
        ("issue_date", Value::Date(date)),
        ("seller_vkn", Value::Text(seller_vkn)),
        ("seller_name", Value::Text(seller_name)),
        ("iban", account(&accounts(root))),
        ("buyer_vkn", Value::Text(buyer_vkn)),
        ("buyer_name", Value::Text(buyer_name)),
        ("ettn", Value::Text(ettn)),
        ("net", amounts.money("cbc:TaxExclusiveAmount", net)?),
        ("vat", amounts.money("cac:TaxTotal", taxes.vat)?),
        (
            "withheld",
            amounts.money("cac:WithholdingTaxTotal", withheld)?,
        ),
        ("total", amounts.money("cbc:PayableAmount", total)?),
        (
            "remarks",
            Value::List(remarks.into_iter().map(Value::Text).collect()),
        ),
    ];
    let fields = fields.map(|(name, value)| (name.to_owned(), value));
    let fields = Record::new(fields).map_err(|_| missing("cbc:ID"))?;
    Ok(Invoice { fields, notes })
}

fn lines(root: &Node, totals: &Node, amounts: &Amounts, net: Dec) -> Result<(), Reason> {
    let mut sum = Dec::ZERO;
    let mut any = false;
    for line in root.all("cac:InvoiceLine") {
        any = true;
        sum = plus(sum, amounts.need(line, "cbc:LineExtensionAmount")?)?;
    }
    if !any {
        return Err(missing("cac:InvoiceLine"));
    }
    let Some(node) = totals.one("cbc:LineExtensionAmount")? else {
        if sum != net {
            let found = format!("{sum}, {net}");
            return Err(Reason::new("lines_differ", None, &found));
        }
        return Ok(());
    };
    let gross = amounts.read(node)?;
    if sum != gross && sum != net {
        return Err(Reason::new(
            "lines_differ",
            None,
            &format!("{sum}, {gross}"),
        ));
    }
    let less = amounts.or_zero(totals, "cbc:AllowanceTotalAmount")?;
    let more = amounts.or_zero(totals, "cbc:ChargeTotalAmount")?;
    let expected = plus(minus(gross, less)?, more)?;
    if expected != net && gross != net {
        agree("cbc:TaxExclusiveAmount", net, expected)?;
    }
    Ok(())
}

fn raw(root: &Node) -> String {
    let one = |of: &Node, name: &str| {
        of.all(name)
            .next()
            .map(|node| node.text.trim().to_owned())
            .unwrap_or_default()
    };
    let mut parts: Vec<String> = [
        "cbc:ID",
        "cbc:InvoiceTypeCode",
        "cbc:IssueDate",
        "cbc:DocumentCurrencyCode",
    ]
    .iter()
    .map(|name| one(root, name))
    .collect();
    if let Ok((number, name)) = party(root, SELLER) {
        parts.extend([number, name]);
    }
    if let Some(totals) = root.all("cac:LegalMonetaryTotal").next() {
        parts.push(one(totals, "cbc:TaxInclusiveAmount"));
        parts.push(one(totals, "cbc:PayableAmount"));
    }
    parts.retain(|part| !part.is_empty());
    cut(&parts.join(" | "), 2_000)
}

pub(crate) fn origin(input: &str, name: &str) -> Result<Sources, FileFault> {
    Origin::new(input, name, None, None)
        .and_then(|origin| Sources::new(vec![origin]))
        .map_err(|fault| FileFault::new(fault.name(), name))
}

pub(crate) fn name_ends_with(name: &str, ending: &str) -> bool {
    name.len()
        .checked_sub(ending.len())
        .and_then(|at| name.get(at..))
        .is_some_and(|end| end.eq_ignore_ascii_case(ending))
}

fn one(
    file: FolderFile<'_>,
    currency: Currency,
    limits: &Limits,
) -> (String, Result<Invoice, Reason>) {
    if !name_ends_with(file.name, ".xml") {
        return (
            String::new(),
            Err(Reason::new("other_kind", None, file.name)),
        );
    }
    if file.bytes.len() > limits.file {
        return (String::new(), Err(Reason::new("too_large", None, "")));
    }
    let root = match tree(file.bytes, limits) {
        Ok(root) => root,
        Err(fault) => {
            let reason = Reason::new(fault.rule(), None, fault.detail());
            return (String::new(), Err(reason));
        }
    };
    if local(&root.name) != "Invoice" || root.name.starts_with("other:") {
        let reason = Reason::new("not_an_invoice", None, local(&root.name));
        return (raw(&root), Err(reason));
    }
    (raw(&root), invoice(&root, currency))
}

/// `read_efatura`: one row for each invoice of the folder that is the
/// program's input `input`.
///
/// # Errors
///
/// Only when a name cannot be an origin; a file that cannot be read is a
/// rejected line.
pub fn read_efatura<'a>(
    files: impl IntoIterator<Item = FolderFile<'a>>,
    input: &str,
    currency: Currency,
    limits: &Limits,
) -> Result<Read, FileFault> {
    let mut read = Read::default();
    for file in files {
        let sources = origin(input, file.name)?;
        let (raw, found) = one(file, currency, limits);
        let row = match found {
            Ok(invoice) => {
                for note in invoice.notes {
                    read.note(note, file.name, About::Files(vec![file.name.to_owned()]));
                }
                Ok(invoice.fields)
            }
            Err(reason) => Err(vec![reason]),
        };
        read.lines.push(Line { sources, raw, row });
    }
    Ok(read)
}
