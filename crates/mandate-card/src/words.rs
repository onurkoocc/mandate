use mandate_lang::canonical::{Digest, raw_digest};
use mandate_runtime::Json;

/// The arrangement of the lines. A change of it needs a new number, so that a
/// text made before is never taken for one made now.
const LAYOUT: &str = "2";

macro_rules! words {
    ($($name:ident: $english:literal,)*) => {
        pub(crate) struct Words {
            $(pub(crate) $name: &'static str,)*
        }

        pub(crate) const ENGLISH: Words = Words {
            $($name: $english,)*
        };

        impl Words {
            fn all(&self) -> Vec<(&'static str, &'static str)> {
                vec![$((stringify!($name), self.$name),)*]
            }
        }
    };
}

words! {
    yes: "yes",
    no: "no",
    nothing: "nothing",
    empty_text: "(an empty text)",
    receipt: "{0}, {1} bytes, in {2}",
    source_part: "{0}, {1}",
    source_row: "{0}, row {1}",
    row: "Row {0}",
    row_from: "Row {0}, from {1}",
    from: "(from {0})",
    one_row: "1 row",
    rows: "{0} rows",
    unaccepted: "{0} (read by a model, not checked by anybody)",
    labelled: "{0}: {1}",

    ask_title: "A question for {0}",
    ask_from: "Asked by a run of {0}.",
    ask_row: "The row it is about:",
    ask_answer: "The answer is {0}.",
    answer_bool: "yes or no",
    answer_choice: "one of: {0}",
    answer_text: "a text",
    answer_int: "a whole number",
    answer_date: "a date",
    answer_money: "an amount in {0}",

    criterion_title: "{0}, please confirm: {1}",
    criterion_from: "Asked by a run of {0}, about these values:",
    criterion_yes: "Approve: it is so, and the run goes on.",
    criterion_no: "Decline: it is not so.",

    write_title: "{0}, please approve a file",
    write_from: "A run of {0} wants to write it. Nothing is written yet.",
    write_file: "Name: {0}",
    write_place: "Place: {0}",
    write_new: "It is a new file. No file that is there is replaced.",
    write_final: "This cannot be undone.",
    write_content: "All that is written:",
    write_yes: "Approve: this file is written, once.",
    write_no: "Decline: it is not written.",

    budget_title: "{0}, a limit is reached",
    budget_from: "The next step of a run of {0} does not fit into this limit: {1}",
    budget_limits: "The limits now:",
    budget_used: "Used so far:",
    budget_yes: "Raise the limits: the run goes on. No limit can be made lower.",
    budget_no: "Decline: the run ends without a result.",
    tokens: "tokens of the model",
    steps: "steps",
    asks: "questions to people",
    seconds: "seconds of work",
    spend: "money for the model",

    reconcile_title: "{0}, please find out whether a file was written",
    reconcile_from: "A run of {0} sent it, and no clear answer came back. Look in the place itself first.",
    reconcile_content: "All that was sent:",
    reconcile_applied: "Applied: the file is there. It is not sent again.",
    reconcile_not_applied: "Not applied: the file is not there. The run may send it again.",
    reconcile_unknown: "Unknown: nobody can find out. It is never sent again, and the run does not succeed.",

    sample_title: "{0}, please check what nobody decided",
    sample_from: "A run of {0} accepted these by its rules, without a person. Nothing is written yet.",
    sample_count: "Shown: {0} of {1}",
    sample_yes: "Yes: they are right, and the run goes on. It writes its files, if it has any.",
    sample_no: "No: the run writes nothing and fails.",


    deadline: "Answer until {0} (UTC). After that this question is closed.",
    no_deadline: "This question has no deadline.",

    package_title: "{0}, please approve the program {1}",
    package_module: "Module {0}, version {1}",
    package_supervised: "Mode: supervised. A person approves each file before it is written.",
    package_live: "Mode: live.",
    given: "What it is given at each start",
    given_one: "{0}",
    reads: "What it reads",
    reads_nothing: "It reads no file.",
    reads_file: "{0}: one file, {1}",
    reads_folder: "{0}: a folder, {1}",
    public: "public",
    internal: "internal",
    confidential: "confidential",
    restricted: "restricted",
    writes: "What it writes",
    writes_nothing: "It writes no file.",
    writes_one: "Into {0}: a file named {1}",
    writes_silent: "It writes without asking a person each time.",
    writes_new: "Only new files. It replaces no file that is there.",
    adapters: "Other programs it uses",
    adapter: "{0}, version {1}, {2}",
    adapter_local: "says that it sends no data out of this computer; nothing holds it to that",
    adapter_sends: "says that it sends data to {0} in {1}, at {2}; nothing holds it to that",
    adapter_final: "{0} cannot be undone",
    adapter_secret: "uses the secret {0} of this computer as {1}",
    model: "The model it asks",
    model_name: "{0} from {1}, at {2}",
    model_revision: "Exactly {0}. An answer from another one stops the run.",
    model_no_revision: "The service gives no exact name. When it changes the model behind this name without saying so, nobody notices.",
    model_recorded: "No model. The answers come from a file with recorded answers, {0}.",
    model_effort: "It is asked to work at the effort {0}.",
    model_usual_effort: "It works at its usual effort.",
    model_length: "One answer has at most {0} tokens.",
    model_secret: "It uses the secret {0} of this computer.",
    model_ollama: "Data goes to the program Ollama on this computer. Before and after each answer the list of Ollama has to say that the model is here.",
    model_unproven: "Data goes to a program on this computer. Nobody can see here whether it hands the data on to another computer.",
    model_sends: "Data goes to {0} in {1}.",
    model_places: "Mandate does not check whether {0} also works on it in other countries.",
    model_global: "The request lets {0} work on it in any country.",
    model_before: "Nothing is sent there, not even to count its tokens, before a card like this one is signed. After that data goes there also in runs of the modes test and dry_run, which write nothing.",
    model_step: "The step {0} asks another model:",
    model_class: "It is given data up to {0}.",
    model_told: "It is told: {0}",
    model_given: "It is given, for each row: {0}",
    limits: "Limits of one run",
    limit: "{0}: {1}",
    spend_estimate: "The money for the model that is counted here in TRY is an estimate. The service sends its bill in its own currency.",
    minutes: "minutes of work",
    questions: "Questions to people",
    questions_none: "It asks no question.",
    questions_one: "At most 1 question in one run, of which the program can ask {0}.",
    questions_many: "At most {0} questions in one run, of which the program can ask {1}.",
    questions_rest: "What is left of them is for a limit that is reached. When none is left, the run stops there.",
    questions_no_limit: "It does not ask when a limit is reached. It stops there.",
    question: "{0}, up to {1}: {2}",
    beside: "Not in that number:",
    beside_files: "an approval by {0} for each file it writes, up to {1}",
    beside_again: "the same question again when an answer came too late",
    beside_sample: "a check by {0} of up to {1} rows that nobody decided",
    beside_unknown: "a question to {0} when nobody knows whether a file was written",
    criteria: "What it holds rows and values to",
    by_rule: "{0}: checked by the rule {1}",
    by_person: "{0}: confirmed by {1}",
    ignored: "What it leaves out, and why",
    stops: "When it stops without a result",
    protection: "Protection",
    protect_runs: "Supervised runs that must succeed before a live one: {0}",
    protect_rows: "Rows shown for a check in each run: {0}",
    protect_stop: "When the service says that another model answered, that answer is not used and the run stops.",
    protect_auto: "When the service says that another model answered, that answer is not used and the run stops. The program allows a later release to start the saved tests by itself then. Going on with another model always needs a new approval.",
    people: "Who decides",
    person: "{0} ({1}): who holds the key {2}",
    owner: "{0} ({1}) approves this program.",
    program: "The whole program, as it runs",
    identity: "What you sign",
    package_library: "Library {0}, version {1}, {2}",
    package_isolation: "It needs no more isolation from this computer than every program of this release has.",
    package_id: "Package {0}",
    binding_id: "Settings of this computer {0}",
    approve_note: "An approval cannot be taken back. It holds until its end date, if it has one, or until your key ends.",

    erase_title: "{0}, please approve an erasure",
    erase_what: "These values are erased for good:",
    erase_runs: "They belong to these runs:",
    erase_waiting: "These runs have no end yet and still need some of the values. What they need is not erased now:",
    erase_stays: "What stays:",
    erase_copies: "Copies that left this ledger: exports, backups and the files themselves.",
    erase_key: "The key of each write. Without it the same write could be made twice. Whoever has this ledger can still guess what it stands for, such as the number of an invoice, and test the guess.",
    erase_chain: "The list of what happened, without these values.",
    of_input: "what a run was given",
    of_manifest: "the names of files and folders",
    of_tariff: "prices",
    noted: "Noted by the reader",
    noted_above: "rows above the column names were not read",
    noted_formula: "a formula gave a value when the file was saved",
    noted_row: "the sheet hides the row",
    noted_column: "the sheet hides a column that was read",
    noted_sheet: "the sheet is hidden",
    noted_merged: "cells are merged and only the first holds a value",
    noted_picture: "there are pictures, which were not read",
    noted_remark: "there are remarks",
    noted_words: "a remark is the amount to pay in words and is not among the remarks",
    noted_payable: "the amount to pay differs from the total with taxes",
    noted_tax: "a tax amount without a name was read as VAT",
    of_card: "texts of cards",
    of_decision_payload: "answers of people",
    of_request: "what was asked",
    of_result: "results",
    of_detail: "details of faults",
    of_params: "what writes were given",
    of_receipt: "receipts of writes",
    of_file: "digests and bytes of files",
    of_subject: "what was checked",

    not_signed: "not signed: {0}",

    kept_software: "Protection of your key: software. The key is a file on this computer, and any program that runs under your account can sign with it.",
    kept_authenticator: "Protection of your key: authenticator. Your browser, your device or a password manager keeps it.",
}

impl Words {
    /// The words for the purpose of a payload (JNL-10).
    pub(crate) fn purpose<'a>(&self, purpose: &'a str) -> &'a str {
        match purpose {
            "input" => self.of_input,
            "manifest" => self.of_manifest,
            "tariff" => self.of_tariff,
            "card" => self.of_card,
            "decision_payload" => self.of_decision_payload,
            "request" => self.of_request,
            "result" => self.of_result,
            "detail" => self.of_detail,
            "params" => self.of_params,
            "receipt" => self.of_receipt,
            "file" => self.of_file,
            "subject" => self.of_subject,
            other => other,
        }
    }

    pub(crate) fn digest(&self, locale: &str) -> Digest {
        let words = self.all().into_iter();
        let words = words.map(|(name, text)| (name.to_owned(), Json::Text(text.to_owned())));
        let of = |text: &str| Json::Text(text.to_owned());
        let whole = Json::Object(
            [
                ("layout".to_owned(), of(LAYOUT)),
                ("locale".to_owned(), of(locale)),
                ("words".to_owned(), Json::Object(words.collect())),
            ]
            .into(),
        );
        raw_digest(whole.to_canonical().as_bytes())
    }
}

/// `text` with `{0}`, `{1}` and so on replaced. What is put in is not looked
/// at again.
pub(crate) fn fill(text: &str, with: &[&str]) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('{') {
        out.push_str(before);
        let Some((number, after)) = after.split_once('}') else {
            break;
        };
        let value = number.parse().ok().and_then(|n: usize| with.get(n));
        out.push_str(value.copied().unwrap_or_default());
        rest = after;
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::{ENGLISH, fill};

    #[test]
    fn what_is_put_in_is_not_read_as_a_template() {
        assert_eq!(fill("{0} and {1}", &["{1}", "b"]), "{1} and b");
        assert_eq!(fill("no more", &["a"]), "no more");
    }

    #[test]
    fn no_word_is_empty() {
        assert!(ENGLISH.all().iter().all(|(_, text)| !text.is_empty()));
    }
}
