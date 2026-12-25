//! The answer key, worked out twice without Mandate: from what was planted,
//! and by the rules of the job from the facts of every document and row.

use crate::month::{Invoice, MONTH, Month, Payment, Set};

#[derive(Debug, PartialEq, Eq)]
pub struct Key {
    pub invoices: Vec<Set>,
    pub payments: Vec<Set>,
}

/// Everything that no trap names belongs together.
pub fn planted(month: &Month) -> Key {
    let mut key = Key {
        invoices: vec![Set::Matched; month.invoices.len()],
        payments: vec![Set::Matched; month.payments.len()],
    };
    for trap in &month.traps {
        for (invoice, set) in &trap.invoices {
            key.invoices[*invoice] = *set;
        }
        for (payment, set) in &trap.payments {
            key.payments[*payment] = *set;
        }
    }
    key
}

fn number(payment: &Payment) -> String {
    payment.no.replace(' ', "")
}

fn folded(name: &str) -> String {
    let fold = |c: char| match c {
        'ç' | 'Ç' => 'c',
        'ğ' | 'Ğ' => 'g',
        'ı' | 'I' | 'i' | 'İ' => 'i',
        'ö' | 'Ö' => 'o',
        'ş' | 'Ş' => 's',
        'ü' | 'Ü' => 'u',
        c => c.to_ascii_lowercase(),
    };
    let two: Vec<&str> = name.split(' ').take(2).collect();
    two.join(" ").chars().map(fold).collect()
}

fn is_seller(month: &Month, invoice: &Invoice, payment: &Payment) -> bool {
    let seller = &month.sellers[invoice.seller];
    match &payment.vkn {
        Some(vkn) => vkn == invoice.buyer.as_ref().unwrap_or(&seller.vkn),
        None => folded(&seller.name) == folded(&payment.seller_name),
    }
}

/// Whether a document gives a reason to ask by itself.
fn is_doubtful(invoice: &Invoice) -> bool {
    !invoice.date.starts_with(MONTH)
        || invoice.hidden.is_some()
        || invoice.order.is_some()
        || invoice.misread.is_some()
}

fn agree(month: &Month, invoice: &Invoice, payment: &Payment) -> bool {
    let sign = if invoice.refund { -1 } else { 1 };
    let usual = &month.sellers[invoice.seller].iban;
    let account = Some(invoice.account.as_ref().unwrap_or(usual));
    is_seller(month, invoice, payment)
        && payment.amount == sign * invoice.total
        && payment.currency == "TRY"
        && !payment.broken
        && (invoice.refund || payment.iban.as_ref() == account)
}

/// The sets by the rules of the job.
pub fn derived(month: &Month) -> Key {
    let mut linked: Vec<Vec<usize>> = vec![Vec::new(); month.invoices.len()];
    let mut payments = vec![Set::OnlyPayment; month.payments.len()];
    for (p, payment) in month.payments.iter().enumerate() {
        let of_number = |i: &usize| month.invoices[*i].no == number(payment);
        let same: Vec<usize> = (0..month.invoices.len()).filter(of_number).collect();
        let of_seller = |i: &usize| is_seller(month, &month.invoices[*i], payment);
        let mut own: Vec<usize> = same.iter().copied().filter(of_seller).collect();
        if own.is_empty() {
            own = same;
        }
        for i in own {
            linked[i].push(p);
        }
    }
    let mut invoices = vec![Set::OnlyInvoice; month.invoices.len()];
    for (i, invoice) in month.invoices.iter().enumerate() {
        let is_copy = |o: &Invoice| o.no == invoice.no && o.seller == invoice.seller;
        let copies = month.invoices.iter().filter(|o| is_copy(o)).count();
        let of = &linked[i];
        let good = |p: &usize| agree(month, invoice, &month.payments[*p]);
        let clean = copies == 1 && !is_doubtful(invoice);
        let set = match of.as_slice() {
            [] if clean => Set::OnlyInvoice,
            [one] if clean && good(one) => Set::Matched,
            _ => Set::Ask,
        };
        invoices[i] = set;
        for p in of {
            payments[*p] = set;
        }
    }
    Key { invoices, payments }
}
