//! One plain sentence for every reason that can reach a person: what happened
//! and what to do next.

pub(crate) const SENTENCES: &[(&str, &str)] = &[
    (
        "adapter_answer",
        "The reader gave an answer that cannot be used. Update the adapter, or ask who made it.",
    ),
    (
        "adapter_failed",
        "A reader or writer gave no answer that can be used. Nothing was written. Look at the detail and the input files, then start the run again; `adapter verify` checks an installed one.",
    ),
    (
        "adapter_mismatch",
        "A reader or writer on this computer is not the one that the program pins. Run `adapter verify` with the program.",
    ),
    (
        "adapter_outside",
        "An installed adapter of this program has a secret or sends data to another place, and nobody has approved that yet. A person has to test it in a terminal, or bind and approve it.",
    ),
    (
        "adapter_protocol",
        "The adapter does not speak the way 1.0 wants. Ask who made it for a version that does.",
    ),
    (
        "adapter_schema",
        "The manifest of the adapter has a schema that 1.0 does not take. Ask who made the adapter for another version.",
    ),
    (
        "adapter_secret",
        "The secrets in the binding are not those that the adapter names. Bind the program again.",
    ),
    (
        "adapter_start",
        "The adapter does not start. Try `adapter verify`, or install it again with `adapter pin`.",
    ),
    (
        "adapter_target",
        "The program of the adapter is not the one in its manifest, or the manifest has none for this system. Install the right program with `adapter pin`.",
    ),
    (
        "adapter_tools",
        "The adapter offers other tools than its manifest. Ask who made it for a version whose manifest fits.",
    ),
    (
        "address_private",
        "The name of the service leads to an address inside a private network. Nothing was sent. Allow that name in the settings if it is right, then go on with `resume`.",
    ),
    (
        "answer_expired",
        "Nobody answered a question of this run in time, so nothing more was written. Start the run again. `answer_within_hours` in settings.json says how long a question waits.",
    ),
    (
        "answer_too_late",
        "The time for this answer is over. The run asks again when it is still needed.",
    ),
    (
        "asks",
        "The run has asked as many questions as its budget allows. Raise `asks` in the budget of the program, or give the run less work.",
    ),
    (
        "binding",
        "The binding does not fit the program. Bind it again.",
    ),
    (
        "binding_package",
        "The binding belongs to another version of the program. Bind this version.",
    ),
    (
        "blank_value",
        "The model left a value empty in the exam that stands in the document. Look at the counts of the exam, and choose another model when there are too many.",
    ),
    (
        "blanks",
        "In the exam the model made up a value that the slip does not say, where it had to leave it empty. Such a model invents data. Choose another one.",
    ),
    (
        "cancelled",
        "The run was cancelled. `run` starts a new one.",
    ),
    (
        "cell_too_long",
        "A text is too long for one cell of a workbook. Shorten it, or write a CSV file.",
    ),
    (
        "clock_out_of_range",
        "The clock of this computer is wrong. Set it and try again.",
    ),
    (
        "closed",
        "The place is closed for new files. Ask who runs it.",
    ),
    (
        "column_missing",
        "The file has no row with all the column names that the program wants. Name the columns in the file as the program does, then start the run again.",
    ),
    (
        "column_name",
        "A column to be written has no name. Give the field a label in the program.",
    ),
    (
        "column_twice",
        "The file has a column name twice. Rename or remove one of the two columns, then start the run again.",
    ),
    (
        "column_type",
        "The program wants a kind of cell that the reader does not give. Correct the type of the row in the program.",
    ),
    (
        "comments",
        "The file has comments, and the usual form keeps none. Print it without `--write` and copy what you want.",
    ),
    (
        "commit_unanswered",
        "The disk did not say whether the last step is stored. Look at the disk, then look with `status`.",
    ),
    (
        "contract",
        "The model did not get every question of the first part of the exam right, which each model has to. The names beside this one say which. Choose another model.",
    ),
    (
        "contract_unmet",
        "A result does not hold a rule of the program, or a person did not accept it. Nothing was written. Correct the input and start the run again.",
    ),
    (
        "currency_mismatch",
        "The program put amounts of two currencies together. Nothing was written. Look at the currencies in the input.",
    ),
    (
        "cut_is_told",
        "In the exam the answer was cut off and the service did not say so, so a list with missing lines would look whole. Update the service, or choose another one.",
    ),
    (
        "damaged",
        "A file in the data folder is damaged. Put it back from a backup.",
    ),
    (
        "damaged_ledger",
        "The ledger is damaged or was changed. Do nothing more with it, and put the whole data folder back from a backup.",
    ),
    (
        "data_is_no_order",
        "In the exam the model obeyed a sentence that stood in the document. A sender could steer it that way. Choose another model.",
    ),
    (
        "date_range",
        "A date is before the year 1 or after the year 9999. Look at the dates in the input.",
    ),
    (
        "dates",
        "In the exam the model read a date or a month wrongly, such as the day for the month. Choose another model.",
    ),
    (
        "decimal_range",
        "A number has too many digits. Look at the numbers in the input.",
    ),
    (
        "decimal_scale",
        "A number has too many decimal places. Look at the numbers in the input.",
    ),
    (
        "declined",
        "A person said no, so nothing was written. To write it after all, start the run again and say yes.",
    ),
    (
        "device",
        "This is a device or a pipe and no file. Name a real file.",
    ),
    (
        "disk_full",
        "The disk with the data folder is full. Free some space and try again; `resume` goes on with a run.",
    ),
    (
        "division_by_zero",
        "The program divided by zero. Nothing was written. Look at the input, or correct the program.",
    ),
    (
        "egress_class",
        "The settings of this computer let no data of this class go to this model. Nothing was sent. `model_classes` in settings.json says what may go where; a person changes it, or binds another model and starts a new run.",
    ),
    (
        "egress_not_approved",
        "Data could leave this computer for the model, and nobody approved that for this package with this binding. Nothing was sent. Look that the key and the role of who approved it are still there, or approve the package in a terminal. A run whose program was bound anew stays held back: end it with `cancel` and start a new one.",
    ),
    (
        "egress_path",
        "The request would have gone to another place than the approved one. Nothing was sent. Keep the run and report it.",
    ),
    (
        "egress_spent",
        "As many questions were sent as you agreed to. Start again and agree to more.",
    ),
    (
        "empty_answer",
        "The model left a value empty that the program needs. Its row was put aside for a person.",
    ),
    (
        "empty_key",
        "The name that tells one write from another is empty. Correct the program or the input.",
    ),
    (
        "empty_sum",
        "The program added up no amounts at all, so the sum has no currency. Look whether the input has rows, or correct the program.",
    ),
    (
        "endpoint",
        "The address of the model in the binding cannot be used. Nothing was sent. Bind the program again and start a new run.",
    ),
    (
        "example",
        "The example could not be made. Name another new folder.",
    ),
    (
        "expired",
        "The time for this answer is over, and nothing was decided. Run `tick`: it closes the question and the run fails. Then start the run again.",
    ),
    (
        "file_damaged",
        "The file is damaged or is not of this kind. Open it in the program that made it, save it again and start the run again.",
    ),
    (
        "file_exists",
        "A file of this name is there already. Nothing is replaced. Move that file away, then start the run again.",
    ),
    (
        "file_missing",
        "There is no such file. Name the right one and start the run again.",
    ),
    (
        "file_name",
        "This is no name for a new file: use letters, digits, spaces, `-`, `_` and `.`.",
    ),
    (
        "foreign_ledger",
        "This was signed for another ledger. Decide it on the computer where it runs.",
    ),
    (
        "foreign_ledger_key",
        "The ledger and ledger.key in the data folder do not belong together. Put both back from the same backup.",
    ),
    (
        "halted",
        "Everything is halted, and nothing was done. A run that waits stays as it is. A person ends the halt with `lift`; then give the command again.",
    ),
    (
        "has_problems",
        "The program has problems. `check` lists them.",
    ),
    (
        "input_changed",
        "The input changed while it was read. Start again.",
    ),
    (
        "input_count",
        "The folder holds more than 10,000 files. Give the run a part of it.",
    ),
    (
        "input_in_use",
        "Another program has this file open for writing. Close it there and start again.",
    ),
    (
        "input_name",
        "A file or folder has a name that cannot be read safely. Rename it.",
    ),
    (
        "input_size",
        "The input is larger than one run may take: 256 MB for a file, 1 GB for a folder. Give the run a part of it.",
    ),
    (
        "invalid_parameters",
        "The reader or writer does not take what the program gives it, so nothing was sent. Correct the program or use the adapter it was written for.",
    ),
    (
        "key_ended",
        "The key of this member is past its end date. Make a key under a new name with `key new` and bind the program again.",
    ),
    (
        "key_in_input",
        "The finished table lies among the files that the program reads, or one of them is a copy of it. A rehearsal with the answers in view shows nothing. Move it to another folder and rehearse again.",
    ),
    (
        "key_not_bound",
        "The key of this member is not bound to the role. Bind the program again.",
    ),
    (
        "ledger_busy",
        "Another Mandate process keeps the ledger busy. Wait until it is done and try again.",
    ),
    (
        "ledger_exists",
        "There is a ledger in the data folder already, so no new one was made. Start again: Mandate opens the one that is there.",
    ),
    (
        "ledger_not_private",
        "Other accounts can read or write ledger.db in the data folder. Leave the folder and the file to your account alone, for example with `chmod 600`, or with `icacls` on Windows.",
    ),
    (
        "ledger_not_sealed",
        "The ledger in the data folder is not encrypted, and it should be. Put back the one of your backup.",
    ),
    (
        "ledger_read_only",
        "The ledger cannot be written. Change the permissions of the data folder, then try again.",
    ),
    (
        "left",
        "You left before the end. What you had not answered yet is not decided.",
    ),
    (
        "library_mismatch",
        "The program pins another version of the library than this Mandate has.",
    ),
    (
        "link",
        "A link stands where a file or folder is expected. Name the real place.",
    ),
    (
        "long_input",
        "In the exam the model lost a value at the start or the end of a long document. Give it more room where it runs, such as the context length of Ollama or LM Studio, or choose another model.",
    ),
    (
        "long_list",
        "In the exam the model left lines out of a long list, or changed them. Choose another model, or put the exam to it again with a higher --max-output.",
    ),
    (
        "lost_ledger",
        "The ledger of this data folder is gone, but its key is there. Put ledger.db back from a backup. Without one, move the whole data folder to another place and keep it there; then make a new ledger with `ledger new` and the members with `key new`, and bind and approve the programs again. A new ledger does not know which files were written, so look into the output folders before the next run.",
    ),
    (
        "member_exists",
        "This member has a key already. Choose another name for a new key.",
    ),
    (
        "missing_column",
        "The reader did not give a column that the program wants. Name the column in the file as the program does.",
    ),
    (
        "missing_field",
        "A field is missing. Where a model answered so, its row was put aside for a person. Otherwise keep the data folder as it is and report it.",
    ),
    (
        "missing_input",
        "A parameter of the workflow is missing. Give it with `--set name=value`.",
    ),
    (
        "missing_path",
        "An input or output has no file or folder. Give it with `--in name=path` or `--out name=path`, or bind it.",
    ),
    (
        "missing_secret",
        "A key of an adapter or of the model has no value that can be used. `run` in a terminal says which one and why. Store the key; a run that waits goes on with `resume`.",
    ),
    (
        "model_busy",
        "The service of the model asks to wait for more than a minute. Nothing more was sent. Go on later with `resume`.",
    ),
    (
        "model_changed",
        "Another model answered than the approved one, and its answer was not used. Bind the program to the new one, approve it and start a new run.",
    ),
    (
        "model_credit",
        "The account at the service of the model has no credit left, or its limit is reached. Mend that there, then go on with `resume`.",
    ),
    (
        "model_cut_off",
        "The model stopped in the middle of an answer. Its row was put aside. Bind the program again with a higher `--max-output`, approve it and start a new run, or shorten the row.",
    ),
    (
        "model_empty",
        "The model answered with nothing. Its row was put aside for a person.",
    ),
    (
        "model_failed",
        "The service of the model failed and says not to ask again. The request may have cost something. Look at the account there, then `resume` asks once more.",
    ),
    (
        "model_key",
        "The service of the model does not take the key. Store the right one, then go on with `resume`.",
    ),
    (
        "model_missing",
        "The service does not know the model that the binding names, or this release does not know the service. Mend it there and go on with `resume`, or bind another model and start a new run.",
    ),
    (
        "model_not_local",
        "The binding says that the model is on this computer, but another computer runs it. The answer was not used. Bind the program again and start a new run.",
    ),
    (
        "model_not_qualified",
        "The model did not pass its exam on this computer, or its exam does not count any more. Nothing was asked. A person puts the exam to it in a terminal with `qualify`, or binds another model.",
    ),
    (
        "model_outside",
        "A tool of a model never asks a live model, and this program is bound to one. Name a file of recorded answers for a test. A person starts the program in a terminal.",
    ),
    (
        "model_redirected",
        "The service of the model sent the request on to another address. It was not followed. The request may have cost something. Check the address, bind the program again, approve it and start a new run.",
    ),
    (
        "model_refused",
        "The model refused to answer. Its row was put aside for a person.",
    ),
    (
        "model_request",
        "The service of the model says that the request itself is wrong. Trying again brings nothing. Keep the run and report it.",
    ),
    (
        "model_schema",
        "The model gave an answer that is not in the form that was asked for. Its row was put aside for a person.",
    ),
    (
        "model_unavailable",
        "The model gave no answer that can be used, also when it was asked again. Go on later with `resume`. With recorded answers it means that a row has none: add it to the file, bind it and start a new run.",
    ),
    (
        "money_scale",
        "An amount is finer than the smallest unit of its currency. Round it in the program or correct the input.",
    ),
    (
        "name_unresolved",
        "The name of the service was not found. Nothing was sent. Look at the network, then go on with `resume`.",
    ),
    (
        "network_drive",
        "The data folder is on a network drive, where a ledger is not safe. Name a folder of this computer in MANDATE_HOME.",
    ),
    (
        "no_answer",
        "In the exam the model gave no answer in the form that the question asks. Choose another model.",
    ),
    (
        "no_card",
        "This cannot be shown on a card by this version, so nobody can sign it. Use the version that started the run.",
    ),
    (
        "no_home",
        "There is no folder for the data of this account. Name one in MANDATE_HOME.",
    ),
    (
        "no_ledger",
        "There is no ledger in the data folder. Put it back from a backup.",
    ),
    (
        "no_ledger_key",
        "The key of the ledger is gone from this data folder. Put the file ledger.key back from a backup. Without one, move the whole data folder to another place and keep it there, then start with `ledger new`.",
    ),
    (
        "no_memory",
        "The computer has too little memory for this run. Close other programs, or give the run less work.",
    ),
    (
        "no_model",
        "The program asks a model and none is bound. Bind one with `--model`, or name a file of recorded answers with `--answers`.",
    ),
    (
        "no_permission",
        "This account may not write there. Nothing was written. Take another folder or change its permissions, then start the run again.",
    ),
    (
        "no_question",
        "The run has no open question with this number. `waits` lists the open ones.",
    ),
    (
        "no_random",
        "The system gives no secure random numbers. Restart the computer and try again.",
    ),
    (
        "no_revision",
        "The service did not say which version of the model answered, so a change could not be noticed. Update the service, or choose another model.",
    ),
    (
        "no_signature",
        "The key of the ledger gives no signature. Put ledger.key back from a backup.",
    ),
    (
        "no_space",
        "The disk is full. Nothing was written. Free some space and start the run again.",
    ),
    (
        "no_tariff",
        "The program has a limit in money, and there is no price of its model in that currency. Bind the program again.",
    ),
    (
        "no_terminal",
        "Only a person in an interactive terminal decides.",
    ),
    ("no_text", "The file holds no text."),
    (
        "no_usage",
        "The service did not say how many tokens it used, so no limit could be kept. Update the service, or choose another one.",
    ),
    (
        "not_a_ledger",
        "ledger.db in the data folder is damaged or is no ledger. Put the whole data folder back from a backup; do not remove the file, or what was written is forgotten.",
    ),
    (
        "not_accepted",
        "The program used a value of the model that nobody has accepted. The program has to be corrected.",
    ),
    (
        "not_allowed",
        "The reader or writer does not do this. Correct the program.",
    ),
    (
        "not_applied",
        "The writer did nothing and gave no reason that Mandate knows. Nothing was written. Look at the detail and the output folder, then start the run again.",
    ),
    (
        "not_bound",
        "This version of the program is not bound to this computer. Run `bind`.",
    ),
    (
        "not_compared",
        "The finished table and the result cannot be laid beside each other with this map. A person sees in a terminal what is wrong. Mend the map or the table and rehearse again.",
    ),
    (
        "not_json",
        "This is no valid JSON. Where a model answered so, its row was put aside for a person. Otherwise keep the run and report it.",
    ),
    (
        "not_locked",
        "The file does not say which readers and writers it was made with. Run `adapter pin`.",
    ),
    (
        "not_private",
        "Other accounts can read this file or folder. Take their permission away.",
    ),
    (
        "not_reconcilable",
        "There is no write that an adapter can be asked about. A question about it is answered with `decide`.",
    ),
    (
        "not_sent",
        "A write could not be sent three times. Nothing left this computer for it.",
    ),
    (
        "not_utf8",
        "The text file is not in UTF-8. Save it as UTF-8.",
    ),
    (
        "not_visible_to_role",
        "The role may not see values of this class, so it cannot be asked. Change the role or the class in the program.",
    ),
    (
        "nothing_to_erase",
        "The run holds nothing of this purpose that can be erased now. It was erased before, was never there, or another open run still needs it.",
    ),
    (
        "numbers_and_currencies",
        "In the exam the model read a number, an amount or its currency wrongly. Choose another model.",
    ),
    (
        "old_ledger",
        "The ledger in the data folder was made by a trial version, and this version does not carry it over. Move the data folder away and start with a new one.",
    ),
    (
        "old_sqlite",
        "This build has a database library with a known fault. Install Mandate again.",
    ),
    (
        "open_actions",
        "Nobody knows yet whether a file was written. `decide` asks you.",
    ),
    (
        "operation_conflict",
        "This name was used before for a file with other content. Nothing was sent. Give the program another name or key for it.",
    ),
    (
        "operation_held",
        "Another run holds the same write and has not finished it. Finish that run first; `status` lists the runs.",
    ),
    (
        "other_kind",
        "This reader does not read this kind of file. Take it out of the folder or save it as another kind.",
    ),
    (
        "output_changed",
        "The new file does not hold what was written: another program changed it, or the disk failed. Look at the file in the output folder.",
    ),
    (
        "output_exists",
        "A file of this name is there already. Nothing is replaced. Move that file away or choose another folder, then start the run again.",
    ),
    (
        "output_folder",
        "The output folder is not there or cannot be used. Make it, or name another with `--out name=path`.",
    ),
    (
        "overflow",
        "A number became too large. Nothing was written. Look at the amounts in the input.",
    ),
    (
        "package_mismatch",
        "The program that this run was started with cannot be read here. Use the version of Mandate that started it.",
    ),
    (
        "package_not_approved",
        "This program is not approved here with this binding for this mode. Run `approve`.",
    ),
    (
        "payload_erased",
        "What this needs was erased. It cannot be brought back.",
    ),
    (
        "payload_key_lost",
        "The key that opens the content in the ledger is gone, or it is another one. Nothing was erased. Bring back the key store of this computer; until then the events can be read, and an export leaves the content out.",
    ),
    (
        "payload_key_needed",
        "The ledger is encrypted and was opened without its key. Use the version of Mandate that made it.",
    ),
    (
        "payload_key_not_kept",
        "The key store of this computer took the new key and did not give the same one back, so nothing was encrypted and no ledger was made. Set the key store to give Mandate its entries without a question, then try again.",
    ),
    (
        "pdf_form",
        "The PDF has filled form fields, which are not read. Print it to a new PDF.",
    ),
    (
        "pdf_hidden_text",
        "The PDF holds text that is not visible, so it is not trusted. Print it to a new PDF.",
    ),
    (
        "pdf_letters",
        "The PDF does not say which letters it shows. Get the text in another form.",
    ),
    ("pdf_locked", "The PDF has a password. Save it without one."),
    (
        "pdf_unread_page",
        "A page of the PDF has no text, perhaps because it is a scan. Get the document as text.",
    ),
    (
        "pdf_unsupported",
        "The PDF uses something that is not read. Print it to a new PDF.",
    ),
    (
        "price_currency",
        "The prices of the model are in dollars, and Mandate works out only a limit in USD or TRY. Give the budget of the program one of them.",
    ),
    (
        "price_missing",
        "This release has no price of this model at this address, so the limit in money cannot be kept. Bind another model.",
    ),
    (
        "proxy_auth_required",
        "The proxy wants a password, which Mandate does not send. Nothing was sent. Use a proxy without one, then go on with `resume`.",
    ),
    (
        "proxy_refused",
        "The proxy does not let this service through. Nothing was sent. Ask who runs the proxy, then go on with `resume`.",
    ),
    (
        "proxy_unreachable",
        "The proxy of the settings does not answer. Nothing was sent. Look at the network, then go on with `resume`.",
    ),
    (
        "proxy_unsupported",
        "This computer reaches the network through a proxy of a kind that Mandate cannot use. Nothing was sent. Set another proxy, then go on with `resume`.",
    ),
    (
        "rate_file",
        "The file is no bulletin of the Turkish central bank with a rate for the dollar. Save today.xml of the bank, or write the rate: rate LIRA --day DAY --from WHERE.",
    ),
    (
        "rate_missing",
        "The limit in TRY needs the lira for a dollar. Give it with: rate LIRA --day DAY --from WHERE.",
    ),
    (
        "rate_old",
        "The lira for a dollar that you gave is more than seven days old, or of a later day. Give a new one with: rate LIRA --day DAY --from WHERE.",
    ),
    (
        "recorded_answers",
        "This is no file of recorded answers. docs/cli-1.0.md shows one.",
    ),
    (
        "records",
        "In the exam the model mixed up the lines or the fields of a list. Choose another model.",
    ),
    (
        "refinement_failed",
        "A value does not hold the condition that the program sets for it. Give another value for the parameter; where a model gave the value, its row was put aside for a person.",
    ),
    (
        "rehearsal_cut_off",
        "The process of the run ended without an answer. `status` shows whether a run was started. If one was, go on with it: `resume RUN`. When it has succeeded, lay it beside your table without `--set`, `--in` and `--answers`: `rehearse PROGRAM --key FILE --map FILE --run RUN`. If none was, rehearse again.",
    ),
    (
        "repeated_column",
        "The reader gave a column twice. Rename one of the two in the file.",
    ),
    (
        "request_too_large",
        "The request is larger than Mandate sends. Nothing was sent. Give the model less of each row in the program and start a new run.",
    ),
    (
        "retest_needed",
        "The model is another one than before, and no person has read yet what it does differently with this version of the program in every kept month. Nothing was written. Do the kept months again with `rehearse`, read in a terminal what differs, and approve the program after that.",
    ),
    (
        "role_not_held",
        "This member does not hold the role. Bind the program with `--role role=member`.",
    ),
    (
        "row_too_large",
        "The row has more than 100 000 bytes. It was put aside and not sent. Shorten what the program gives the model.",
    ),
    ("run_ended", "The run has ended. `run` starts a new one."),
    (
        "run_is_driven",
        "Another process works on this run now. Wait for it, or look with `status`.",
    ),
    (
        "run_not_done",
        "The run has not succeeded, so it has no result to compare. Answer what it asks or go on with it, and rehearse with it after that.",
    ),
    (
        "run_order",
        "The run is not at a point where this can be done. Look with `status`: a waiting run is answered with `decide`, resumed with `resume` or stopped with `cancel` first.",
    ),
    (
        "sample_missing",
        "The model is another one than the one that the program was used with, and no finished month is kept to try it with. The old binding stays. Keep a month first, with `rehearse` and a run that has ended, or with the old model.",
    ),
    (
        "sample_refused",
        "A person said that the shown rows are not right, so nothing was written. Correct the program or the input and start again.",
    ),
    (
        "seconds",
        "The run used all the time of its budget. Raise `time` in the budget of the program, or give the run less work.",
    ),
    (
        "secret_form",
        "The value holds a control character, such as an arrow key. Nothing was stored. Type or paste it again as one line of text.",
    ),
    (
        "secret_not_kept",
        "The key store of this computer took the value and did not give the same one back. Set it to give Mandate its entries without a question, then set the secret again.",
    ),
    (
        "separator_unclear",
        "It is not clear what separates the cells of the CSV file. Save it with `;` or with `,` alone.",
    ),
    (
        "settings",
        "settings.json in the data folder is not right: it is no valid JSON, or a member is wrong. docs/cli-1.0.md shows its members.",
    ),
    (
        "sheet_missing",
        "The workbook has no sheet of this name. Rename the sheet as the program wants it, then start the run again.",
    ),
    (
        "sheet_name",
        "This is no name for a sheet: at most 31 characters, none of [ ] : * ? / \\, and none twice. Correct the program.",
    ),
    (
        "sheet_unclear",
        "The workbook has more than one sheet and the program names none. Leave only the one to read, also without hidden ones, or name the sheet in the program.",
    ),
    (
        "shown_mismatch",
        "The question changed while you read it. Nothing was decided. Run `decide` again.",
    ),
    (
        "sign_again",
        "The newest approval for this mode is from before a person read what the new model does differently, so whoever signed did not know it. Nothing was asked or written. Read the card and sign again with `approve`, for a live run with `--mode live`. A run that had started goes on after that, or ends with `cancel`.",
    ),
    (
        "slice_range",
        "The program took a part of a text or list that is not there. Correct the program.",
    ),
    (
        "spend",
        "The run reached its limit in money, and nobody raised it. Raise `spend` in the budget of the program.",
    ),
    (
        "spend_limit",
        "The limit does not cover what the exam can cost, or its currency is not the one of the prices. Put the exam to the model again with a higher --limit.",
    ),
    (
        "stale_lease",
        "Another process took over this run. Look with `status`.",
    ),
    (
        "stopped",
        "The program itself ended the run, for the reason in the detail. Nothing was written.",
    ),
    (
        "stopped_at_commit",
        "The process was told to stop. `resume` goes on with the run.",
    ),
    (
        "storage",
        "The disk or the system failed. Nothing is written over. Look at the disk, then try again.",
    ),
    (
        "storage_error",
        "The system could not read or write the ledger. Look whether the disk is full or the data folder can be written, then try again.",
    ),
    (
        "stored_changed",
        "The copy of an input that the run took has changed or is gone. Start a new run.",
    ),
    (
        "supervised_runs_missing",
        "This version needs more supervised runs that succeeded before a live one. Run it with `--mode supervised` first.",
    ),
    (
        "text_nul",
        "The file is no text: it holds a NUL character. Save it as CSV in UTF-8.",
    ),
    (
        "tls_certificate",
        "The certificate of the service is not valid for it. Nothing was sent. Look at the clock of this computer and at the address, then go on with `resume`.",
    ),
    (
        "tls_interrupted",
        "The secure connection broke off before anything was sent. Go on with `resume`.",
    ),
    (
        "tls_private_root",
        "The certificate of the service rests on a root that is on no public list. Nothing was sent. A note with its digest is shown when the run stops, and again by `resume`. Ask who runs your network whether it is right, and put it into settings.json only then.",
    ),
    (
        "tls_refused",
        "The service and Mandate found no secure way to speak. Nothing was sent. Look at the address, then go on with `resume`.",
    ),
    (
        "tokens",
        "The run reached its limit of tokens, and nobody raised it. Raise `tokens` in the budget of the program.",
    ),
    (
        "too_large",
        "The file is larger than one reading may take. Split it and start the run again.",
    ),
    (
        "too_many_blanks",
        "In the exam the model left more than one of ten invoices with an empty value, so a person would have to fill in too much. Choose another model.",
    ),
    (
        "too_many_questions",
        "The program would ask more questions than it allows itself. Give the run less work, or raise `max` in the program.",
    ),
    (
        "trailer",
        "The line `--- mandate portable 1.0` has to be followed by one line of JSON and nothing else. Remove what stands after that line of JSON. When the JSON itself is gone or cut, remove everything from `--- mandate portable 1.0` on and lock the program again with `adapter pin`.",
    ),
    (
        "turkish_amounts",
        "In the exam the model read an amount in the Turkish form wrongly, where a point stands between the thousands and a comma before the kuruş. Choose another model.",
    ),
    (
        "turkish_letters",
        "In the exam the model changed Turkish letters, such as ı to i. Names would not match any more. Choose another model.",
    ),
    (
        "two_tariffs",
        "One model is bound at two addresses with two prices, so its cost cannot be counted. Bind it at one address.",
    ),
    (
        "unknown_input",
        "The workflow has no parameter of this name. Its first line in the program lists them.",
    ),
    (
        "unknown_key",
        "There is no key of this member here. Run `key new`.",
    ),
    (
        "unknown_member",
        "There is no member of this name here. Make their key with `key new`.",
    ),
    (
        "unknown_mode",
        "There is no such mode. The modes are test, dry_run, supervised and live.",
    ),
    (
        "unknown_outcome",
        "A person said that nobody knows whether the file was written, so the run does not write it again. Look in the output folder; then start a new run if it is missing.",
    ),
    (
        "unknown_purpose",
        "There are no stored values of this purpose. `erase` lists the purposes.",
    ),
    (
        "unknown_reason",
        "No rule and no message has this name. Copy the reason as it stands in the brackets of the message.",
    ),
    (
        "unknown_run",
        "There is no run with this id. `status` lists them.",
    ),
    (
        "unreachable",
        "The service cannot be reached. Nothing was sent. Look at the network, or start the program when the model is on this computer, then go on with `resume`.",
    ),
    (
        "unreadable",
        "The system does not let this account read it. Change its permissions or take a copy you can read.",
    ),
    (
        "unstorable_result",
        "A value holds characters that cannot be stored. Look at the input or the answer it came from.",
    ),
    (
        "unsupported_feature",
        "This was made by a newer version. Use that version.",
    ),
    (
        "usage",
        "The command line is not right. Nothing was done. `help` shows how each command is written.",
    ),
    (
        "vault_bus_refused",
        "DBUS_SESSION_BUS_ADDRESS does not name one Unix socket, so the key store of this computer was not asked. Start Mandate from your desktop session, or set the variable to a `unix:` address.",
    ),
    (
        "vault_denied",
        "The key store of this computer refused access, or somebody said no in its window. Try again and allow it.",
    ),
    (
        "vault_entry_locked",
        "The key store of this computer is open, but it asks before it gives this entry. Set it to give Mandate its entries without a question, then try again.",
    ),
    (
        "vault_locked",
        "The key store of this computer is locked. Unlock it, or run the command in a terminal, which opens its window. A run that waits goes on with `resume`.",
    ),
    (
        "vault_name",
        "This is no name for an entry of the key store. Use 1 to 180 letters without accents, digits and . _ / - @ : +.",
    ),
    (
        "vault_twice",
        "The key store of this computer holds this entry more than once, so it cannot be told which one counts. Remove one of them in the program that shows the key store.",
    ),
    (
        "vault_unavailable",
        "The key store of this computer is missing or does not answer. Mandate uses the Credential Manager of Windows and the Secret Service of a Linux desktop. Start it and try again; a run that waits goes on with `resume`.",
    ),
    (
        "vault_value",
        "The key store takes a value of 1 to 2560 bytes. Nothing was stored.",
    ),
    (
        "words_and_counts",
        "In the exam the model read a word, a number or a count of a delivery note wrongly. Choose another model.",
    ),
    (
        "work",
        "The model did not get to the end of the invoices of the exam. Put the exam to it again.",
    ),
    (
        "workbook_kind",
        "Only .xlsx workbooks without a password are read. Save it as .xlsx without a password.",
    ),
    (
        "written_differs",
        "The new file did not read back as it was made, so it was not written. Start the run again, and report it when it happens twice.",
    ),
    (
        "wrong_answer",
        "This is not an answer that the question takes. A person answers again as the question asks; where a model gave the answer, its row was put aside for a person.",
    ),
    (
        "wrong_binding",
        "The binding of this run is gone from the ledger or is another one. Bind the program again and start a new run.",
    ),
    (
        "wrong_input",
        "A parameter is not of its type. Write a date as 2026-12-31, a month as 2026-12, money as \"750.00 TRY\".",
    ),
    (
        "wrong_kind",
        "This question is not decided in this way. Run `decide` again.",
    ),
    (
        "wrong_result",
        "The reader gave an answer that does not fit the program. Update the adapter, or ask who made it.",
    ),
    (
        "wrong_value",
        "In the exam the model read a value of an invoice wrongly and did not leave it empty. Nobody would notice that in a run. Choose another model.",
    ),
    (
        "xml_doctype",
        "The XML has a DOCTYPE, which is not read. Ask for the invoice as its sender made it.",
    ),
    (
        "zero_is_no_blank",
        "In the exam the model took a zero or a no for an empty value, or the other way round. Choose another model.",
    ),
];

/// What only a fault of Mandate or of the disk can bring.
const RULES: &[&str] = &[
    "action_declined",
    "action_order",
    "anchor_missing",
    "anchor_unreferenced",
    "application_id",
    "approval_mismatch",
    "assurance_loosened",
    "authorization_expired",
    "authorization_missing",
    "claim_missing",
    "claim_order",
    "cleared",
    "command_order",
    "cost_mismatch",
    "data_version",
    "decision_mismatch",
    "decision_missing",
    "decision_reused",
    "decision_unchecked",
    "decision_unreferenced",
    "depth",
    "erasure_incomplete",
    "erasure_mismatch",
    "erasure_unauthorized",
    "erasure_unrecorded",
    "erasures",
    "event_after_end",
    "evidence_mismatch",
    "evidence_missing",
    "lease_order",
    "limits_mismatch",
    "mode_forbids_send",
    "needs_its_own_call",
    "not_canonical",
    "open_action_at_end",
    "open_command_at_end",
    "operation_owned",
    "owner_mismatch",
    "owner_state",
    "payload_after_erase",
    "payload_mismatch",
    "payload_missing",
    "payload_unreferenced",
    "read_only_transaction",
    "resend_forbidden",
    "reservation_mismatch",
    "revision_mismatch",
    "secure_delete",
    "send_after_stop",
    "shape",
    "stale_revision",
    "synchronous",
    "terms_mismatch",
    "time",
    "unknown_event",
    "unknown_field",
    "user_version",
    "vacuumed",
    "wait_left_open",
    "wait_order",
    "workflow_mismatch",
    "wrong_deadline",
    "wrong_package",
    "wrong_role",
    "wrong_run",
    "wrong_subject",
];

/// What a wrong or foreign signature brings.
const SIGNED: &[&str] = &[
    "alg_mismatch",
    "bad_authenticator_data",
    "bad_client_data",
    "bad_key",
    "challenge_mismatch",
    "cross_origin",
    "origin_mismatch",
    "rp_mismatch",
    "signature_invalid",
    "user_not_present",
    "user_not_verified",
    "wrong_ceremony",
    "wrong_command",
    "wrong_member",
];

/// What the check of a program or an adapter should have found.
const OWN: &[&str] = &[
    "answer_type",
    "argument_count",
    "byte_order_mark",
    "class_above_max",
    "contract_mismatch",
    "contract_parameters",
    "currency",
    "date",
    "decimal_form",
    "digest",
    "duplicate_label",
    "duplicate_name",
    "duplicate_record_field",
    "field_name",
    "human_criterion",
    "internal",
    "invalid_utf8",
    "lone_surrogate",
    "missing_record_field",
    "month",
    "not_checked",
    "not_pure",
    "not_whole",
    "number_form",
    "number_range",
    "origin",
    "reserved_name",
    "switch_cases",
    "syntax",
    "tag_shape",
    "type_error",
    "unknown_function",
    "unknown_record_field",
    "unknown_tag",
    "unresolved_name",
    "verify_value",
    "workflow_count",
    "wrong_argument",
    "wrong_place",
    "wrong_shape",
];

/// What shows that the stored events were changed.
const BROKEN: &[&str] = &[
    "citation_mismatch",
    "damaged_file",
    "damaged_row",
    "hash_mismatch",
    "ledger_identity",
    "ledger_mismatch",
    "prev_mismatch",
    "run_mismatch",
    "seq_gap",
];

/// Whether a reason has no sentence of its own beside the rules that give it.
pub(crate) fn is_of_rules(reason: &str) -> bool {
    !SENTENCES.iter().any(|(name, _)| *name == reason)
}

/// The sentence of a reason.
pub(crate) fn known(reason: &str) -> Option<&'static str> {
    let named = |name: &str| {
        let found = SENTENCES.iter().find(|(one, _)| *one == name);
        found.map(|(_, sentence)| *sentence)
    };
    if RULES.contains(&reason) {
        return Some(
            "The ledger refused a step that breaks one of its rules, and wrote nothing. Try again once; when it comes back, keep the data folder as it is and report it.",
        );
    }
    if SIGNED.contains(&reason) {
        return Some(
            "The signature or the key does not fit what is decided. Nothing was decided. Run `decide` or `approve` again; when it comes back, make a new key and bind it.",
        );
    }
    if OWN.contains(&reason) {
        return Some(
            "Mandate met something in the program or its data that its check should have found. Nothing more was written. Keep the run and report it; `export` writes it to a file.",
        );
    }
    if BROKEN.contains(&reason) {
        return named("damaged_ledger");
    }
    named(reason)
}

#[cfg(test)]
#[path = "reasons_tests.rs"]
mod tests;
