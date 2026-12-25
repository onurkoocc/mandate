use mandate_runtime::{Dec, Json};

use crate::text::Lines;
use crate::words::{Words, fill};
use crate::{AnswerForm, Request, Setting};

pub(crate) fn text(request: &Request, setting: &Setting<'_>, words: &Words) -> String {
    let mut out = Lines::new(words);
    let (role, workflow) = (setting.role, setting.workflow);
    match request {
        Request::Ask {
            question,
            shown,
            answer,
        } => {
            out.put(0, words.ask_title, &[role]);
            out.put(0, words.ask_from, &[workflow]);
            out.gap();
            out.line(0, question);
            if !shown.is_empty() {
                out.part(words.ask_row, &[]);
                out.all(1, shown);
            }
            out.part(words.ask_answer, &[&form(answer, words)]);
        }
        Request::Criterion { label, shown } => {
            out.put(0, words.criterion_title, &[role, label]);
            out.put(0, words.criterion_from, &[workflow]);
            out.gap();
            out.all(1, shown);
            out.part(words.criterion_yes, &[]);
            out.put(0, words.criterion_no, &[]);
        }
        Request::Write {
            output,
            file,
            shown,
            irreversible,
        } => {
            out.put(0, words.write_title, &[role]);
            out.put(0, words.write_from, &[workflow]);
            out.part(words.write_file, &[file]);
            out.put(0, words.write_place, &[output]);
            out.put(0, words.write_new, &[]);
            if *irreversible {
                out.put(0, words.write_final, &[]);
            }
            out.part(words.write_content, &[]);
            out.all(1, shown);
            out.part(words.write_yes, &[]);
            out.put(0, words.write_no, &[]);
        }
        Request::Sample { rows, of } => {
            out.put(0, words.sample_title, &[role]);
            out.put(0, words.sample_from, &[workflow]);
            let shown = rows.len().to_string();
            out.put(0, words.sample_count, &[&shown, &of.to_string()]);
            out.gap();
            out.rows(1, rows);
            out.part(words.sample_yes, &[]);
            out.put(0, words.sample_no, &[]);
        }
        Request::Budget {
            dimension,
            limits,
            used,
        } => {
            out.put(0, words.budget_title, &[role]);
            out.put(0, words.budget_from, &[workflow, limit(dimension, words)]);
            out.part(words.budget_limits, &[]);
            amounts(&mut out, limits);
            out.part(words.budget_used, &[]);
            amounts(&mut out, used);
            out.part(words.budget_yes, &[]);
            out.put(0, words.budget_no, &[]);
        }
        Request::Reconcile {
            output,
            file,
            shown,
        } => {
            out.put(0, words.reconcile_title, &[role]);
            out.put(0, words.reconcile_from, &[workflow]);
            out.part(words.write_file, &[file]);
            out.put(0, words.write_place, &[output]);
            out.part(words.reconcile_content, &[]);
            out.all(1, shown);
            out.part(words.reconcile_applied, &[]);
            out.put(0, words.reconcile_not_applied, &[]);
            out.put(0, words.reconcile_unknown, &[]);
        }
        Request::Retest { approved, found } => {
            out.put(0, words.retest_title, &[role]);
            out.put(0, words.retest_from, &[workflow]);
            out.part(words.retest_approved, &[approved]);
            out.put(0, words.retest_found, &[found]);
            out.part(words.retest_yes, &[]);
            out.put(0, words.retest_no, &[]);
        }
    }
    match setting.deadline {
        Some(deadline) => out.part(words.deadline, &[&time(deadline)]),
        None => out.part(words.no_deadline, &[]),
    }
    out.finish()
}

fn form(answer: &AnswerForm, words: &Words) -> String {
    match answer {
        AnswerForm::Bool => words.answer_bool.to_owned(),
        AnswerForm::Int => words.answer_int.to_owned(),
        AnswerForm::Text => words.answer_text.to_owned(),
        AnswerForm::Date => words.answer_date.to_owned(),
        AnswerForm::Money(currency) => fill(words.answer_money, &[currency]),
        AnswerForm::Enum { choices, .. } => {
            let labels: Vec<&str> = choices.iter().map(|one| one.label.as_str()).collect();
            fill(words.answer_choice, &[&labels.join(", ")])
        }
    }
}

pub(crate) fn limit<'a>(dimension: &'a str, words: &Words) -> &'a str {
    match dimension {
        "tokens" => words.tokens,
        "steps" => words.steps,
        "asks" => words.asks,
        "seconds" => words.seconds,
        "spend" => words.spend,
        other => other,
    }
}

fn amounts(out: &mut Lines<'_>, amounts: &Json) {
    let Json::Object(members) = amounts else {
        return;
    };
    for (name, amount) in members {
        let label = limit(name, out.words);
        match amount {
            Json::Number(n) => out.put(1, out.words.limit, &[label, n]),
            Json::Object(spend) => {
                for (currency, amount) in spend {
                    let amount = match amount {
                        Json::Text(amount) => Dec::parse(amount).map(|n| n.to_string()),
                        _ => continue,
                    };
                    let amount = format!("{} {currency}", amount.unwrap_or_default());
                    out.put(1, out.words.limit, &[label, &amount]);
                }
            }
            _ => {}
        }
    }
}

/// `2027-01-15T08:00:00.000Z` as `2027-01-15 08:00:00.000`.
fn time(time: &str) -> String {
    time.trim_end_matches('Z').replacen('T', " ", 1)
}
