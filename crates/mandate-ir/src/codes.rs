//! The table of diagnostic codes: each code with its title and its
//! explanation, which `mandate explain <code>` prints.
//!
//! The table is plain constant data. Up to language 0.5 it is the TypeScript
//! compiler's (`CODES`, frozen at the tag `ts-reference-final`), row for row, in
//! its order and with its texts; the test `codes` in `tests/vectors.rs`
//! holds those rows to `vectors/codes.json`, which
//! was written from it. From language 0.6 on, new
//! codes are added here alone, as rows whose [`Reference`] is
//! [`Reference::Rust`]; such a row is not in `vectors/codes.json`.
//!
//! A code is written with its prefix, as diagnostics carry it (`MDT-E0103`).

use crate::tags::Language;

/// Which compiler is the reference for a row of the table: the one whose
/// text the row must equal, and which a test holds it to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reference {
    /// The TypeScript compiler's `CODES`: the row equals the one in
    /// `vectors/codes.json`.
    TypeScript,
    /// The Rust compiler alone: the code was added in language 0.6 or later
    /// and the TypeScript compiler does not have it.
    Rust,
}

/// One row of the table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CodeRow {
    /// The code with its prefix, such as `MDT-E0103`.
    pub code: &'static str,
    /// The title, one short line.
    pub title: &'static str,
    /// The explanation `mandate explain` prints.
    pub explain: &'static str,
    /// The compiler that is the reference for this row.
    pub reference: Reference,
}

/// The rows, in the order of the TypeScript table, then the codes added in
/// Rust in the order they were added.
pub const CODES: &[CodeRow] = &[
    CodeRow {
        code: "MDT-E0101",
        title: "Syntax error",
        explain: "The .mdt text could not be read: an invalid token, a missing delimiter, or a reserved keyword used as a name.",
        reference: Reference::TypeScript,
    },
    CodeRow {
        code: "MDT-E0102",
        title: "Duplicate JSON key",
        explain: "An IR object repeats a key. JSON parsers disagree on which copy wins, so the IR rejects the input before schema validation (S01).",
        reference: Reference::TypeScript,
    },
    CodeRow {
        code: "MDT-E0103",
        title: "Unsupported language version",
        explain: "The `language` field is missing or names a version this compiler does not read. Versions are never loaded on a best-effort basis; migrate explicitly (S02, §3.5).",
        reference: Reference::TypeScript,
    },
    CodeRow {
        code: "MDT-E0104",
        title: "IR schema violation",
        explain: "The IR does not match the closed schema in spec/ir.schema.json: an unknown field, a missing field, or a value of the wrong shape (S02).",
        reference: Reference::TypeScript,
    },
    CodeRow {
        code: "MDT-E0105",
        title: "Resource limit exceeded",
        explain: "The program exceeds a 0.1 reference-profile limit: 1 MiB of source, JSON depth 64, 64 definitions, or 1000 statically expanded nodes per workflow (§3.4).",
        reference: Reference::TypeScript,
    },
    CodeRow {
        code: "MDT-E0106",
        title: "Number not representable",
        explain: "IR numbers are integers within ±(2^53−1). Fractions and exponents are rejected rather than rounded; write decimals as strings and money as integer micro-units (S11).",
        reference: Reference::TypeScript,
    },
    CodeRow {
        code: "MDT-E0107",
        title: "Invalid Unicode",
        explain: "A string holds a lone UTF-16 surrogate, which has no canonical encoding. Text is never normalized silently (S11).",
        reference: Reference::TypeScript,
    },
    CodeRow {
        code: "MDT-E0108",
        title: "Malformed JSON",
        explain: "The input is not well-formed JSON.",
        reference: Reference::TypeScript,
    },
    CodeRow {
        code: "MDT-E0120",
        title: "Unresolved name",
        explain: "A reference names no type, capability, agent, skill, contract, effect or variable in scope (S03). When one close match exists, the diagnostic carries a repair patch.",
        reference: Reference::TypeScript,
    },
    CodeRow {
        code: "MDT-E0121",
        title: "Duplicate name",
        explain: "Two definitions, parameters, fields, skills, criteria or branches in the same scope share a name.",
        reference: Reference::TypeScript,
    },
    CodeRow {
        code: "MDT-E0130",
        title: "Stale base",
        explain: "An IR patch was written against a program hash that is no longer current. Re-read the program and rebase the patch (S12).",
        reference: Reference::TypeScript,
    },
    CodeRow {
        code: "MDT-E0131",
        title: "Patch cannot be applied",
        explain: "An IR patch operation is unsupported or its path does not exist in the program.",
        reference: Reference::TypeScript,
    },
    CodeRow {
        code: "MDT-E0140",
        title: "Malformed lock file",
        explain: "mandate.lock.json does not match spec/lock.schema.json, or a model it locks has no tariff. A lock is read strictly, like the IR: unknown fields and fractional prices are errors (spec/lock.md).",
        reference: Reference::TypeScript,
    },
    CodeRow {
        code: "MDT-E0141",
        title: "Model tier not locked",
        explain: "A capability names a model tier that the lock file does not map to a model, an effort and a tariff. The runtime refuses to load such a package (BACKLOG K10, K11).",
        reference: Reference::TypeScript,
    },
    CodeRow {
        code: "MDT-E0142",
        title: "Imported module not locked",
        explain: "A program imports a module that the lock file does not pin, or a loaded module whose program hash differs from the one the lock pins. A run's imported modules, such as its system model, are fixed by hash (S09, INV-02); a changed module is a new lock and a new package.",
        reference: Reference::TypeScript,
    },
    CodeRow {
        code: "MDT-E0201",
        title: "Type mismatch",
        explain: "A value's type does not match what the position expects: a wrong argument count, a different nominal type, or a plain T where Verified<T> is required.",
        reference: Reference::TypeScript,
    },
    CodeRow {
        code: "MDT-E0202",
        title: "Unknown field",
        explain: "A field access or record literal names a field the type does not have.",
        reference: Reference::TypeScript,
    },
    CodeRow {
        code: "MDT-E0203",
        title: "Missing field",
        explain: "A record literal leaves out fields its type requires.",
        reference: Reference::TypeScript,
    },
    CodeRow {
        code: "MDT-E0204",
        title: "Not a Path",
        explain: "A text literal stands where a Path is expected but breaks the Path rule (K68): a Path is relative to the working copy's root, its segments are separated by `/`, and it has no empty, `.` or `..` segment, no leading `/`, and no ``, `:` or NUL. A model's answer that breaks the rule is refused by schema validation at run time (G14).",
        reference: Reference::TypeScript,
    },
    CodeRow {
        code: "MDT-E0210",
        title: "Inferred value where T is expected",
        explain: "Model output (Inferred<T>) is used where a plain or verified T is required, for example as a critical effect parameter or to steer control flow. Verify it against a contract first, or use a decision policy (R1, R4, D1).",
        reference: Reference::TypeScript,
    },
    CodeRow {
        code: "MDT-E0211",
        title: "Untrusted value where T is expected",
        explain: "Content from outside the program (files, network, people, remote agents) is used where a trusted T is required. Untrusted<T> must be verified before use (§5.2).",
        reference: Reference::TypeScript,
    },
    CodeRow {
        code: "MDT-E0212",
        title: "Verified against a different contract",
        explain: "A value verified against one contract is used where a value verified against another is required. Verified<T, C> names its contract, and only C satisfies it.",
        reference: Reference::TypeScript,
    },
    CodeRow {
        code: "MDT-E0213",
        title: "Protected type produced by a program",
        explain: "Evidence, Authorization, Receipt and Verified are produced only by the runtime. A model, a host function or a record literal cannot create them (§5.2).",
        reference: Reference::TypeScript,
    },
    CodeRow {
        code: "MDT-E0215",
        title: "Untrusted text in an instruction position",
        explain: "Untrusted or model-produced text appears in the instruction part of a prompt or picks a capability's scope. Pass it as data with quote(…) (R5, §5.4).",
        reference: Reference::TypeScript,
    },
    CodeRow {
        code: "MDT-E0220",
        title: "Data class above what the model may receive",
        explain: "Data of a higher class (§5.5: public < internal < confidential < restricted) is sent to a model capability whose max_class is lower. model.infer allows internal data unless it says otherwise.",
        reference: Reference::TypeScript,
    },
    CodeRow {
        code: "MDT-E0230",
        title: "Non-exhaustive switch",
        explain: "A switch leaves out variants of the type it matches. A switch on a decision outcome must handle Uncertain (D2).",
        reference: Reference::TypeScript,
    },
    CodeRow {
        code: "MDT-E0231",
        title: "Switch on a raw decision",
        explain: "A switch matches a Decision<T> directly. Apply a decision policy (threshold, top_margin, abstain_if) first, so that \"an option was chosen\" and \"there is enough support to choose\" stay separate (D2).",
        reference: Reference::TypeScript,
    },
    CodeRow {
        code: "MDT-W0232",
        title: "Choice without an out-of-scope option",
        explain: "A Choice<T> has no option such as Other, Irrelevant or OutOfScope, so the model must force every input into a listed option (D8).",
        reference: Reference::TypeScript,
    },
    CodeRow {
        code: "MDT-E0233",
        title: "Too many Choice options",
        explain: "A Choice<T> has more than 255 options.",
        reference: Reference::TypeScript,
    },
    CodeRow {
        code: "MDT-W0207",
        title: "peek on model output",
        explain: "peek(…) reads an Inferred value as a plain one. Use it only for read-only inspection, never to steer effects (R7).",
        reference: Reference::TypeScript,
    },
    CodeRow {
        code: "MDT-E0301",
        title: "Capability not in scope",
        explain: "An effect is used where no capability authorizes it: in a workflow's body, by an agent's skill, or by a delegation whose granted capabilities leave it out (C1).",
        reference: Reference::TypeScript,
    },
    CodeRow {
        code: "MDT-E0305",
        title: "Capability widened",
        explain: "narrow(…) asks for a scope that is not inside the capability it narrows. Capabilities can only shrink (C3).",
        reference: Reference::TypeScript,
    },
    CodeRow {
        code: "MDT-W0310",
        title: "Unused capability",
        explain: "A workflow or agent holds a capability that nothing it runs uses. The generated sandbox policy is the upper bound of real use, so unused authority should be removed.",
        reference: Reference::TypeScript,
    },
    CodeRow {
        code: "MDT-W0311",
        title: "Policy and real use disagree",
        explain: "In learning mode, an agent's sandbox denied an access its policy does not allow, and recorded it (MXC captureDenials). Either the agent needs it, and its capability must grow (a governance change a person approves), or the agent reached for something it should not. The denial stayed denied; this is feedback, not a grant. `mandate denials <run>` exports a run's report and `mandate check <program> --denials <report>` reports it (§11.3, §12.2).",
        reference: Reference::TypeScript,
    },
    CodeRow {
        code: "MDT-E0320",
        title: "Overlapping writes in par",
        explain: "Two branches of a par block can write the same scope. Write capabilities (fs.write, git.*) must be disjoint across branches; read capabilities may be shared (C5).",
        reference: Reference::TypeScript,
    },
    CodeRow {
        code: "MDT-E0401",
        title: "Undeclared effect",
        explain: "A function or skill uses an effect it does not declare, or a public function does not declare its effects at all (§6.2).",
        reference: Reference::TypeScript,
    },
    CodeRow {
        code: "MDT-E0402",
        title: "Unknown effect",
        explain: "An effect list names an effect that is neither built in, in the standard library, nor declared with `effect`.",
        reference: Reference::TypeScript,
    },
    CodeRow {
        code: "MDT-E0403",
        title: "Missing idempotency",
        explain: "A critical effect is declared without `idempotency required`, or called without `idempotent_by <business key>` (§8.4).",
        reference: Reference::TypeScript,
    },
    CodeRow {
        code: "MDT-E0405",
        title: "Irreversible effect without human approval",
        explain: "An irreversible effect runs with no earlier human.approve and no argument verified by a contract that requires one (§6.3).",
        reference: Reference::TypeScript,
    },
    CodeRow {
        code: "MDT-E0408",
        title: "External write outside a workflow",
        explain: "A critical effect runs inside a function, a skill or a contract. External writes happen only in a workflow, through prepare → authorize → commit (§8.8).",
        reference: Reference::TypeScript,
    },
    CodeRow {
        code: "MDT-E0501",
        title: "Child budgets exceed the parent",
        explain: "The budgets a workflow hands to its delegates add up to more than its own. Money and tokens add up across par branches; wall-clock time takes the longest branch; loops multiply by max_iter. The facts carry the breakdown.",
        reference: Reference::TypeScript,
    },
    CodeRow {
        code: "MDT-E0502",
        title: "Unbounded loop or recursion",
        explain: "A loop has neither max_iter nor until, or functions and workflows call each other in a cycle. Static node and budget bounds need both to be bounded.",
        reference: Reference::TypeScript,
    },
    CodeRow {
        code: "MDT-E0503",
        title: "Agent loop without a step limit",
        explain: "A skill without a body runs as an agent loop, and neither it nor its agent sets `steps` in its budget (§8.2).",
        reference: Reference::TypeScript,
    },
    CodeRow {
        code: "MDT-E0504",
        title: "Budget currency mismatch",
        explain: "A child budget is in a different currency from its parent. Currencies are never converted implicitly (§5.3).",
        reference: Reference::TypeScript,
    },
    CodeRow {
        code: "MDT-W0504",
        title: "Budget below the computed upper bound",
        explain: "An agent loop's declared tokens or spend is less than its steps times the per-call upper bound from the lock file: the locked input and output limits, priced as if nothing hits the cache (§8.6, K12). The skill may run out of budget before it can finish. The facts carry the bound.",
        reference: Reference::TypeScript,
    },
    CodeRow {
        code: "MDT-W0601",
        title: "Static criterion checked at run time",
        explain: "A `static` acceptance criterion cannot be proved at compile time, so it becomes a run-time check (Appendix B: E0601 falls back to a warning).",
        reference: Reference::TypeScript,
    },
    CodeRow {
        code: "MDT-E0603",
        title: "Criterion satisfied only by review",
        explain: "An acceptance criterion is satisfied only by review(…). A second model agreeing is not evidence; pair it with a static check, a test or a human (§10.2).",
        reference: Reference::TypeScript,
    },
    CodeRow {
        code: "MDT-E0701",
        title: "Delegated authority not a subset",
        explain: "`with caps` hands over a capability that the calling context or the agent does not hold. Delegation can only narrow authority (C2).",
        reference: Reference::TypeScript,
    },
    CodeRow {
        code: "MDT-E0710",
        title: "restart_all over external effects",
        explain: "A par block supervised by restart_all contains branches with external effects. Children must use their own retry classes (§8.7).",
        reference: Reference::TypeScript,
    },
    CodeRow {
        code: "MDT-E0711",
        title: "Dynamic spawn",
        explain: "spawn is not available in 0.1. Use delegate, par or a bounded map (§9.1). From 0.4 a lead agent plans work while a run is going with `plan Agent.skill(…) within envelope` (spec/envelope.md \"plan\").",
        reference: Reference::TypeScript,
    },
    CodeRow {
        code: "MDT-E0712",
        title: "UnknownOutcome restarted",
        explain: "An UnknownOutcome error is handled with a strategy other than reconcile. Restarting could repeat an external effect (§8.7).",
        reference: Reference::TypeScript,
    },
    CodeRow {
        code: "MDT-E0713",
        title: "Too many restarts",
        explain: "restart(max: n) asks for more than 5 retries.",
        reference: Reference::TypeScript,
    },
    CodeRow {
        code: "MDT-E0714",
        title: "Unknown supervision strategy",
        explain: "A supervise clause names a strategy the runtime does not run, or one that does not fit where it is: a par block takes fail_fast or restart_all; a delegation takes restart(max, backoff), escalate(human) or degrade(to: Agent). An unknown strategy is refused, never ignored (§8.7).",
        reference: Reference::TypeScript,
    },
    CodeRow {
        code: "MDT-E0715",
        title: "Fallback is not equivalent",
        explain: "degrade(to: F) must name an agent that does the same job with no more authority: F has the same skill with the same parameter and result types, holds no capability the original agent lacks, and holds what the call hands over with `with caps` (§8.7).",
        reference: Reference::TypeScript,
    },
    CodeRow {
        code: "MDT-E1001",
        title: "Interface without exactly one provider",
        explain: "Every interface of a system model is provided by exactly one component (`provides`). The provider answers for changes to it, and its spec file is read at the provider's base commit (design doc 9 §2.1).",
        reference: Reference::TypeScript,
    },
    CodeRow {
        code: "MDT-E1002",
        title: "Capability over a component or an environment cannot be opened",
        explain: "component.read, component.write, component.exec and component.repo take components of the system model. component.write takes paths inside the component; component.exec runs only the build or test commands the component declares. A capability that stands for several values (one per command) cannot be narrowed as one. env.deploy and env.migrate take environments of the system model, and data.read an environment and its declared reads (design doc 9 §2.2, §5).",
        reference: Reference::TypeScript,
    },
    CodeRow {
        code: "MDT-E1003",
        title: "Component working copies overlap",
        explain: "Two components have the same root, or one root lies inside the other. Each component's working copy is its own, so sandboxes, write scopes and changes are told apart by root (C5 across components).",
        reference: Reference::TypeScript,
    },
    CodeRow {
        code: "MDT-E1004",
        title: "Read does not match its declaration",
        explain: "A declared read runs one SELECT statement (or a log filter) whose values come only from its parameters: every `:name` placeholder is a parameter and every parameter is used, and parameters are scalars. Model output can be a parameter value, never query text (design doc 9 §5.1, K43).",
        reference: Reference::TypeScript,
    },
    CodeRow {
        code: "MDT-E1005",
        title: "Read above its environment's class",
        explain: "A read returns rows of a higher data class than the environment it belongs to declares. An environment's class is the most sensitive data it holds; a program cannot lower a class (§5.5).",
        reference: Reference::TypeScript,
    },
    CodeRow {
        code: "MDT-E1006",
        title: "Environment tier does not bind",
        explain: "An environment sets the least authorization tier for effects in it: `authorize deploy by human(role: \"release_manager\")` (design doc 9 §5.3). The tier is the organization's, not the program's, so it lives in the system model and a change to it is a governance change. It must name a critical effect, since nothing else is ever authorized. At run time the stronger of the tier and the runtime's policy applies; a program cannot lower it.",
        reference: Reference::TypeScript,
    },
    CodeRow {
        code: "MDT-E1007",
        title: "Governance pattern not relative",
        explain: "A component's `governance` pattern must be relative to its repository's root, like the files it matches: no leading `/`, no empty, `.` or `..` segment, no ``, `:` or NUL. Its patterns are added to the language's governance-class files (CI workflows, lockfiles, agent settings, the Mandate lock, CODEOWNERS); an action carrying such a file needs the component owner's approval (K70).",
        reference: Reference::TypeScript,
    },
    CodeRow {
        code: "MDT-E1101",
        title: "Change set order breaks the interface graph",
        explain: "A change set declares how interfaces change. For an additive change, the provider lands before every member that consumes the interface, and the provider is a member of the set. When no order can satisfy the graph (a cycle), the change must be split into steps (design doc 9 §3.3).",
        reference: Reference::TypeScript,
    },
    CodeRow {
        code: "MDT-E1102",
        title: "Change set order does not list its members",
        explain: "A change set's `order` names every member exactly once; it is the order in which the members are committed (design doc 9 §3.2).",
        reference: Reference::TypeScript,
    },
    CodeRow {
        code: "MDT-E1103",
        title: "Breaking change in one change set",
        explain: "An interface that changes in a breaking way cannot change in one step: some consumer would break between two merges. Plan it as expand → migrate → contract: add the new form, move every consumer to it, then remove the old one, each its own change set (design doc 9 §3.3).",
        reference: Reference::TypeScript,
    },
    CodeRow {
        code: "MDT-E1104",
        title: "Change set member is not a critical effect",
        explain: "Each member of a change set is the external action that lands one component's change (git.merge, git.open_pr, deploy …), so it is a critical effect, prepared, authorized and committed like one (design doc 9 §3.2).",
        reference: Reference::TypeScript,
    },
    CodeRow {
        code: "MDT-E1105",
        title: "Change set without a verified plan",
        explain: "A change set lands a plan that was accepted before any code was written: its plan argument must be Verified against a contract. The set digest covers the plan, so an approval of the set is an approval of this plan's change (design doc 9 §3.4).",
        reference: Reference::TypeScript,
    },
    CodeRow {
        code: "MDT-E1201",
        title: "Read not as declared",
        explain: "data.read runs a read an environment declares: data.read(env.read, param: value, …, max_class: c). Every parameter is passed once, by name, and nothing else; values are bound as parameters and never become query text (K43). max_class is a data class; fields above it come back masked, typed Masked (design doc 9 §5.1).",
        reference: Reference::TypeScript,
    },
    CodeRow {
        code: "MDT-E1501",
        title: "Role not declared",
        explain: "In a 0.4 module, every place that names a role names a `role` definition of the module or one imported with `use`: human.approve and human.ask, an escalation, a change set's approvers, a component's owner, an environment's authorization, and an envelope's owner and approvals. The text form `role: \"code_owner\"` resolves by the same name. The lock says who holds a role (spec/envelope.md \"Roles\").",
        reference: Reference::TypeScript,
    },
    CodeRow {
        code: "MDT-E1502",
        title: "Role not bound",
        explain: "A decision in a 0.4 package is signed by a member, so every role the package names is bound to at least one member under `roles` in the lock, which then has format mandate/lock/0.4. Reported when `mandate check` is given the lock; the runtime refuses the package with `unbound_role` (spec/envelope.md \"The lock: members and roles\").",
        reference: Reference::TypeScript,
    },
    CodeRow {
        code: "MDT-E1503",
        title: "`distinct_from` without an earlier approval",
        explain: "human.approve(role: r, distinct_from: q) asks for an approval by a different person than the one who approved as q. The approvals of one criterion open one after the other, so q is the role of an approval earlier in the same contract criterion (spec/envelope.md \"distinct_from\", H02).",
        reference: Reference::TypeScript,
    },
    CodeRow {
        code: "MDT-E1701",
        title: "Malformed envelope",
        explain: "An envelope gives `owner`, `caps`, and a `budget` with `agents`: the role that approves it, the upper bound of authority and the upper bound of what the run may spend and start. A workflow with an envelope writes no `caps` or `budget` of its own; the envelope's take their place (spec/envelope.md \"The envelope\").",
        reference: Reference::TypeScript,
    },
    CodeRow {
        code: "MDT-E1702",
        title: "Unbounded map",
        explain: "A map says how many elements it accepts at most: `max n`. Inside an envelope `max` may be left out when the body starts a delegation, itself or in a function it calls, since the envelope's `agents` then bounds it. A list longer than the bound is refused before any item runs (spec/envelope.md \"map\", N08).",
        reference: Reference::TypeScript,
    },
    CodeRow {
        code: "MDT-E1703",
        title: "Map concurrency above the envelope",
        explain: "`par k` on a map runs at most k items at once. Inside an envelope, k is at most `spawn.max_concurrent`, the most delegations in flight in the whole run (spec/envelope.md \"map\").",
        reference: Reference::TypeScript,
    },
    CodeRow {
        code: "MDT-E1704",
        title: "Envelope approval names a non-critical or uncovered effect",
        explain: "`approve E by r` in an envelope says that effect E is authorized only by a decision of role r. E is a critical effect, and a capability in the envelope's `caps` covers it; an approval for an effect the run could never perform protects nothing (spec/envelope.md \"What it declares\").",
        reference: Reference::TypeScript,
    },
    CodeRow {
        code: "MDT-E1705",
        title: "Not allowed in a sub-program",
        explain: "A sub-program a lead submits defines only types, constants, capabilities, functions, local agents and one workflow. It cannot define roles, contracts, effects, externs, a system model, a remote agent or an envelope, and it cannot `plan`. Its workflow takes no parameters, and what the runtime's skeleton says of the module (its name, version, language and its one import) stays (spec/envelope.md \"The sub-program\", N09).",
        reference: Reference::TypeScript,
    },
    CodeRow {
        code: "MDT-E1706",
        title: "Sub-program does not fit the envelope",
        explain: "A sub-program is admitted only when it fits what is left of the envelope: its workflow's capabilities lie inside the envelope's and clear of writes in flight, its budget names every dimension the run is limited in and is within the remainder, its time ends before the run's deadline, and what it sends to a model is within `spawn.max_class` and within what that model may receive of the lead's own data class. The fact `dimension` names what does not fit: `capability`, `write_scope`, a ledger dimension such as `tokens` or `spend:USD`, `time` or `data_class`. The diagnostic is returned to the lead; nothing runs (spec/envelope.md \"The sub-program\", N01, N02).",
        reference: Reference::TypeScript,
    },
    CodeRow {
        code: "MDT-E1707",
        title: "`plan` outside an envelope",
        explain: "`plan Agent.skill(…) within envelope` lets a lead agent submit sub-programs, so it is allowed only in the body of a workflow that has an envelope, which bounds everything they do (spec/envelope.md \"plan\").",
        reference: Reference::TypeScript,
    },
    CodeRow {
        code: "MDT-E1708",
        title: "Person or critical effect in a map body",
        explain: "Nothing in a map body waits for a person, and it has no critical effect: each item would wait or be authorized on its own. That covers a human.* step, escalate, pause, `supervise escalate`, a verify against a contract a person approves, a function that holds one of these, a critical effect and a change set. Ask once about the list after the map, or land a batch with a change set after it (spec/envelope.md \"map\").",
        reference: Reference::TypeScript,
    },
    CodeRow {
        code: "MDT-E1709",
        title: "Amendment narrows the envelope",
        explain: "An amendment of an envelope only widens it. The new envelope holds every capability the old one held; its budget names the same dimensions, each with at least the old amount; `spawn.max_concurrent` and `spawn.max_class` are no lower, and no bound is added where there was none. What ran under the old envelope then still lies inside the new one, and nothing that was allowed before is refused after. The owner and the `approve` rules may change (spec/envelope.md \"Amendments\").",
        reference: Reference::TypeScript,
    },
    CodeRow {
        code: "MDT-E1801",
        title: "Unknown method",
        explain: "From 0.5, net.https(hosts: […], methods: […]) may allow only some HTTP methods. `methods` is a non-empty list of bare names from GET, HEAD, POST, PUT, PATCH and DELETE; without it the capability allows any method. A capability with methods covers another only when its hosts do and every method of the other is one of its own. Before 0.5 `methods` is read and means nothing, as it always did (spec/boundary.md \"Language 0.5\").",
        reference: Reference::TypeScript,
    },
    CodeRow {
        code: "MDT-E1802",
        title: "Credential bound outside the sandbox",
        explain: "A lock of format 0.5 binds, under `egress`, a credential name to an agent's requests to a host; the egress proxy puts the credential into those requests, and the sandbox sees only a placeholder. Only an agent that runs in the runtime's sandbox reaches a host through the proxy, so the agent is a local agent of the program that no executor such as Managed Agents runs, and the host is one its own net.https capabilities hold. The fact `reason` says which does not hold: `not_an_agent`, `remote`, `executor` or `host_not_held` (spec/boundary.md \"Lock 0.5\").",
        reference: Reference::TypeScript,
    },
    CodeRow {
        code: "MDT-E1803",
        title: "Lock field does not apply to the program's language",
        explain: "`isolation` and `egress` in a lock of format 0.5 are read into an agent's sandbox requirement 0.2, which only a program of mandate/0.5 or later has. In a lock packaged with an earlier program they would not apply, and a floor or a credential that silently does not apply misleads whoever reads the lock, so it is refused. Write the program in mandate/0.5, or take the field out. `host` applies to a program of any version (spec/boundary.md \"Lock 0.5\").",
        reference: Reference::TypeScript,
    },
    CodeRow {
        code: "MDT-E1804",
        title: "Imported method limit read without it",
        explain: "A program reads every capability in its own language, imported ones included, and before 0.5 `methods` means nothing. So a program of mandate/0.1 to 0.4 that reaches, through an import, a net.https capability written with `methods` in a module of mandate/0.5 or later would allow any method where the module allows only some. It is refused at the import that brings the definition in. Write the program in mandate/0.5 or later. A `methods` the program writes itself, or a module below 0.5 writes, is read as nothing, as it always was (spec/boundary.md \"Language 0.5\").",
        reference: Reference::TypeScript,
    },
    CodeRow {
        code: "MDT-E0902",
        title: "Sandbox requirement cannot be enforced",
        explain: "The sandbox adapter probed the host and it cannot enforce part of an agent's sandbox requirement: a backend, a path, host or command allow-list, a timeout, or a scope that is not statically known. The run refuses to start the agent (unsupported_sandbox_profile) instead of running it with less isolation (INV-11, G05).",
        reference: Reference::TypeScript,
    },
    CodeRow {
        code: "MDT-E0903",
        title: "Executor binding does not fit",
        explain: "The lock binds agents to an executor such as Claude Managed Agents, and the binding no longer fits: it names an agent the program does not have as a local agent, a bound agent has no single model tier, the lock now maps the tier to another model or effort than the one deployed, the binding was made under another API beta, or its guarantee profile claims more than the executor gives or leaves a guarantee out. Deploy again (`mandate deploy`); a binding is never adjusted at run time (K45, INV-11).",
        reference: Reference::TypeScript,
    },
    CodeRow {
        code: "MDT-E0904",
        title: "Executor cannot hold the locked output limit",
        explain: "Claude Managed Agents cannot cap the output of one model request: the model may write up to its own ceiling. The upper bound of a call (spec/lock.md) and every reservation use the lock's max_output_tokens, so for a tier whose agents run there the lock must state that ceiling (K80).",
        reference: Reference::TypeScript,
    },
    CodeRow {
        code: "MDT-E0906",
        title: "Agent cannot be written as an ACS policy",
        explain: "`mandate target acs` writes each local agent's per-call rules as an ACS manifest and Rego bundle. An agent with a capability that has no static scope, or a spend budget in a currency other than USD (the only one ACS hosts count), cannot be written so that every call is checked. It is left out by name rather than with a weaker rule (INV-11; spec/executors.md).",
        reference: Reference::TypeScript,
    },
    CodeRow {
        code: "MDT-W0907",
        title: "Guarantee not carried by the target",
        explain: "An ACS host checks one call at a time. What one call cannot show is not in the target: the workflow, narrowing at delegation, disjoint writes, the steps budget, progress, the journal, replay, evidence and prepare → authorize → commit. These need the Mandate runtime. The warning lists them, and the target's profile says how each guarantee holds (spec/executors.md).",
        reference: Reference::TypeScript,
    },
    CodeRow {
        code: "MDT-E0905",
        title: "Data class too high for the executor",
        explain: "An agent bound to Claude Managed Agents may send its model data above `internal`. The service keeps session history and is not zero-retention, so such an agent runs on the local runtime instead (K46).",
        reference: Reference::TypeScript,
    },
    CodeRow {
        code: "MDT-E1601",
        title: "Malformed library",
        explain: "A library is a manifest (`mandate.library.json`: `library`, `name`, `version`, `modules`, `requires`, strict JSON) and the module files it lists, each a module of language 0.6 named with the library's name, no two with one name, none defining an `extern` (a library is data and runs no code), each checking with the modules of its own library and of the libraries it requires. `std` and the names under it are the compiler's own. The facts name the library and the problem (`manifest`, `reserved_name`, `missing_file`, `unlisted_file`, `module_does_not_load`, `not_0_6`, `extern`, `module_does_not_check`, `directory_mismatch`, `index`, …) (spec/library.md \"The manifest\").",
        reference: Reference::Rust,
    },
    CodeRow {
        code: "MDT-E1602",
        title: "Definition not public",
        explain: "A module of language 0.6 lets other modules name only its `pub` definitions. This name, in a `use` list (the one place a program of 0.6 names a definition of another module), is a definition of a 0.6 module that is not `pub`. Mark it `pub` in its module, or do not name it. A module names its own definitions freely, and every definition of a module of 0.1 to 0.5 may still be named, from any program (spec/library.md).",
        reference: Reference::Rust,
    },
    CodeRow {
        code: "MDT-E1603",
        title: "0.6 module imported by an earlier program",
        explain: "A program or module of language 0.1 to 0.5 imports a module written in 0.6. It would read the 0.6 definitions by its own rules, which do not know what 0.6 adds. Write the importing program in mandate/0.6. Reported at the `use`; the runtime refuses such a package at load too (load_verification_failed) (spec/library.md).",
        reference: Reference::Rust,
    },
    CodeRow {
        code: "MDT-E1604",
        title: "Import not closed",
        explain: "Every `use` of a program or module of language 0.6 names `std` itself, `std.decision`, the built-in `std.patterns`, a module the check was given (`--module`, the modules of a call or of a package) or a module of a library the lock pins. A `use` of any module but the standard library's also lists the names it brings (`use acme.types.{Order}`): a program of 0.6 names a definition of another module through that list alone, never by its module's path. Before 0.6 an import of a module that is not loaded, and a name written with its module's path, are taken on trust, their types unknown; 0.6 refuses both. Give the module and list the names, or remove the `use`. Reported at the `use` (spec/library.md).",
        reference: Reference::Rust,
    },
    CodeRow {
        code: "MDT-E1605",
        title: "Library does not match the lock",
        explain: "What the check, `add` or `upgrade` is given of a library is not what the lock pins: another version or digest, a module that hashes otherwise, is missing or is not listed, a library the program imports or the check is handed that the lock does not pin, a library the lock pins that was not handed in, or a module pinned twice (in the lock's `modules` and by a library). Trust is in the digest: a version republished with other content is another digest. Add or upgrade the library again (spec/library.md \"Lock 0.6\").",
        reference: Reference::Rust,
    },
    CodeRow {
        code: "MDT-E1606",
        title: "Library requirement not met",
        explain: "A library's `requires` names a library the lock does not pin, or one it pins at a version outside the range; or `add` or `upgrade` finds no version of a library within the range asked for, or is given a range that is not one (`^MAJOR`, `^MAJOR.MINOR`, `^MAJOR.MINOR.PATCH`, or an exact `MAJOR.MINOR.PATCH`) (spec/library.md \"Versions\").",
        reference: Reference::Rust,
    },
    CodeRow {
        code: "MDT-E1607",
        title: "Publication breaks the version rule",
        explain: "`mandate publish` refuses a version already published; a version that widens the authority signature of the highest published version below it, removes one of its criteria or adds a waiver, and is not a major version above it; and a version below which the lowest published version above it, of the same MAJOR, would do one of those three against it. A major version is one whose MAJOR is greater (spec/library.md \"mandate add, upgrade and publish\").",
        reference: Reference::Rust,
    },
    CodeRow {
        code: "MDT-E1608",
        title: "Library within its waiting period or revoked",
        explain: "`add` and `upgrade` resolve a version only once the configuration's `libraries.wait_days` have passed since its `published_at` (a version the lock pins already is not held to the wait again), and never a digest the configuration revokes; with the configuration, `mandate check` refuses a lock that pins a revoked digest. The message names the version and the day it may be resolved (spec/library.md \"Waiting period and revocation\").",
        reference: Reference::Rust,
    },
    CodeRow {
        code: "MDT-E1401",
        title: "Tool without a closed class",
        explain: "Every tool of a connector is either `read_only` or of a write class, never both and never neither. A write tool declares `critical`, `idempotency key p` (a `Text` parameter, in which the runtime sends the operation key; the program does not pass it) and a `retry_class` (`idempotent`, `reconcilable` or `non_retryable`); with `reconcilable`, and only then, `reconcile by r`, a read-only tool of the same connector that takes one `Text` parameter and returns `Untrusted<Option<T>>` where the write returns `Receipt<T>`; and optionally `compensation c`, another write tool of the same connector. The facts name the connector, the tool and the problem (spec/library.md \"Tool classes\").",
        reference: Reference::Rust,
    },
    CodeRow {
        code: "MDT-E1402",
        title: "Malformed connector",
        explain: "A connector is `mcp(\"https://…\")` with one absolute https URL, with no user, password, port, query or fragment, a `version`, a `class` that is a data class (public, internal, confidential or restricted), and at least one tool, each declared once. The facts name the connector and the problem (`url`, `version`, `class`, `no_tool` or `duplicate_tool`) (spec/library.md \"Declaration\").",
        reference: Reference::Rust,
    },
    CodeRow {
        code: "MDT-E1403",
        title: "Tool result of the wrong kind",
        explain: "A `read_only` tool returns `Untrusted<T>`: what it gives is outside content. A write tool returns `Receipt<T>`. Declare the result as the tool's class has it (spec/library.md \"Tool classes\").",
        reference: Reference::Rust,
    },
    CodeRow {
        code: "MDT-E1404",
        title: "Malformed tool.call",
        explain: "`tool.call(c, t…)` names a connector first, one the program defines or lists in a `use`, then at least one tool that connector declares, each by its bare name; a name written twice counts once. Anything else, an argument with a name included, is refused. A `tool.call` has no `.narrow(…)`: write a narrower one with fewer tools (spec/library.md \"tool.call\").",
        reference: Reference::Rust,
    },
    CodeRow {
        code: "MDT-E1405",
        title: "Tool called where it cannot be",
        explain: "A read-only tool is called as an expression in a workflow's body (`let orders = erp.list_open_orders(v)`), or by an agent's loop through a capability its delegation grants; a write tool only as `effect c.t(…) idempotent_by k` in a workflow's body, a critical effect, through prepare, authorize and commit. A read-only tool through `effect`, a write tool as an expression, and any tool in a `fn`, a contract, a skill's body, a constant or a handler are refused (spec/library.md \"tool.call\").",
        reference: Reference::Rust,
    },
    CodeRow {
        code: "MDT-E1406",
        title: "Agent holds a write tool",
        explain: "An agent never holds a write tool of a connector: a `tool.call` that names a tool that is not read-only, in an agent's `caps` or in what a delegation's or a map's `with caps` hands an agent, is refused. A write tool is called by a workflow's body alone, as a critical effect (spec/library.md \"tool.call\").",
        reference: Reference::Rust,
    },
    CodeRow {
        code: "MDT-E1407",
        title: "Connector not bound in the lock",
        explain: "Every connector a package of 0.6 can call, every connector a `tool.call` capability of its workflows and agents names, is bound in the lock under `connectors.<module>.<connector>`, with a credential and the digest of the schema of every tool it declares. This one has no entry, or its entry has no digest for one of its tools. `mandate connector pin` writes the digests (spec/library.md \"The lock binding and schema digests\").",
        reference: Reference::Rust,
    },
    CodeRow {
        code: "MDT-E1408",
        title: "Lock binds no connector of the package",
        explain: "An entry of the lock's `connectors` names a connector that no module of the package defines (the program's own module or a module the check is given), or a tool that the connector does not declare. Remove the entry, or the tool's digest (spec/library.md \"The lock binding and schema digests\").",
        reference: Reference::Rust,
    },
    CodeRow {
        code: "MDT-E1504",
        title: "Waiver of a criterion a person approves",
        explain: "`waive by r…` after a criterion's method names the roles that may waive the criterion in a review. A criterion whose method is or includes human.approve cannot be waived: the person who would waive it is the one it asks. Remove the waiver, or the approval from the criterion (spec/library.md \"waive by\").",
        reference: Reference::Rust,
    },
    CodeRow {
        code: "MDT-E1505",
        title: "Waivable value reaches an irreversible effect",
        explain: "A value verified against a contract with a `waive by` criterion may have been accepted by a person's waiver instead of the criterion, so it never clears an irreversible effect: it is not an argument of one, directly or through a `let`, a field, a function, a map's item or an element of a review's `accepted`, and it does not stand for the approval an irreversible effect needs (E0405). The same holds for a change set that commits an irreversible effect. Verify the value against a contract without a waiver, or ask with human.approve before the effect and pass it a value no waiver touched (spec/library.md \"waive by\").",
        reference: Reference::Rust,
    },
    CodeRow {
        code: "MDT-E1506",
        title: "Review of a list that is not a verifying map's",
        explain: "human.review(results, …) asks a person once about the outcomes of a map: `results` is a name bound by `let`, in the same workflow body, to a `map` whose body ends with `verify x against C(…)` with no `on unmet`. A parameter, a field, the result of a call, a name bound otherwise or bound again, a map that ends with something else, and a review outside a workflow's body are refused; the fact `problem` says which (spec/library.md \"human.review\").",
        reference: Reference::Rust,
    },
    CodeRow {
        code: "MDT-E1507",
        title: "Malformed review",
        explain: "human.review takes its results first, then `role: r` and `deadline: d`, both required, and `escalate_to: r2`, optional, each once: `r` and `r2` name role definitions, `r2` another than `r`, and `d` is a constant Duration above zero. Any other argument, one given twice or one missing is refused; the fact `problem` says which (spec/library.md \"human.review\").",
        reference: Reference::Rust,
    },
    CodeRow {
        code: "MDT-E1508",
        title: "Review role cannot waive",
        explain: "The role a review asks, and the role it escalates to, decide by waiving what their items failed, so each is among the `waive by` roles of every criterion of the contract that has a waiver, and the contract has at least one. A role that could waive nothing is refused (spec/library.md \"human.review\").",
        reference: Reference::Rust,
    },
    CodeRow {
        code: "MDT-E1301",
        title: "Malformed pattern",
        explain: "A pattern has type parameters, then slots, each a name and one of the kinds type, skill(sig) [read_only], tool(sig), effect(sig), contract(sig), role, capability, const T and field(T), then its run parameters, its result and a body that is a block. A slot of another kind, a slot or a type parameter named twice, a signature its kind does not take, a body that is missing, and a slot used in the body other than its kind allows (a skill slot is delegated to, a tool slot called, an effect slot run with `effect`, a contract slot verified against, a const slot read as a value or as a map's max or par) are refused; the fact `problem` says which (spec/library.md \"Patterns\").",
        reference: Reference::Rust,
    },
    CodeRow {
        code: "MDT-E1302",
        title: "Pattern brings authority",
        explain: "A pattern grants itself nothing: it declares no caps, budget or envelope, and its body and its signature name no capability (a definition or a constructor such as fs.write(…)), agent, connector or tool, effect run with `effect`, or role except through a slot, directly or through a function, constant, type or contract of its module that names one. What its body uses is a requirement the applying workflow's caps cover (C1), and the applying program names every agent, tool, effect, role and capability the expansion reaches (INV-21). An imported pattern is checked again where it is applied, at the application (spec/library.md \"What a pattern may not do\").",
        reference: Reference::Rust,
    },
    CodeRow {
        code: "MDT-E1303",
        title: "Not a pattern",
        explain: "`workflow W = P<…>(…)` applies P, which is a pattern definition of the program or a pattern a `use` list names from a module the check is given (one of another module is `pub`, E1602). A name that is no definition, or one of another kind, is refused (spec/library.md \"Application\").",
        reference: Reference::Rust,
    },
    CodeRow {
        code: "MDT-E1304",
        title: "Slots and arguments do not match",
        explain: "An application gives each slot of the pattern exactly one argument, by the slot's name, and as many type arguments as the pattern has type parameters; each argument is of its slot's kind: a type, a skill Agent.skill, a read-only tool c.t, an effect (a user effect, a std effect, or a write tool c.t), a contract, a role, a capability, a constant expression, or a field's name. A slot without an argument, an argument for no slot or given twice, an argument of another kind and another number of type arguments are refused (spec/library.md \"Application\").",
        reference: Reference::Rust,
    },
    CodeRow {
        code: "MDT-E1305",
        title: "Argument does not fit its slot",
        explain: "An argument fits its slot's signature, in the order of how a value is known (spec/core.md §2.1): each parameter type of the slot is accepted where the argument's parameter is expected, and the argument's result where the slot's is (a skill, a tool, an effect); a contract's parameters take the slot's; a constant is of the slot's type, and one a map's max or par reads is a whole number of at least 1; a field is a field of the named record type. A tool's parameter Verified<T> accepts a Verified<T, C> of any contract, and the parameter a write tool names in `idempotency key` is no part of its signature. A `skill(…) read_only` slot is given the skill of an agent that holds no write capability. Whatever fits is checked again in the expansion, as written code (spec/library.md \"Slots\").",
        reference: Reference::Rust,
    },
    CodeRow {
        code: "MDT-E1306",
        title: "Name collision in a pattern",
        explain: "A slot, type parameter or run parameter is named like another of them, or like a definition the pattern's module defines or imports, or like a name the body binds (a `let`, a map's item, a branch, `on unmet`). Where a pattern is applied, no name may mean two things: a name a slot's argument names is not bound by the body around the slot's use, and a definition of the pattern's module that the expansion names is not named otherwise in the applying program, which names it through its `use` list (spec/library.md \"What a pattern may not do\").",
        reference: Reference::Rust,
    },
    CodeRow {
        code: "MDT-E1307",
        title: "Nested or misplaced application",
        explain: "A pattern is applied only as the whole definition of a workflow: `workflow W = P<…>(…)` with the workflow's caps and budget. An application anywhere else (in a body, as a constant or a capability, as a slot's argument, inside a pattern's body), one with an envelope, parameters, a result, a body, `ensures` or handlers of its own, and a name of a pattern used as a value are refused. A check that meets a workflow that was not expanded refuses it too, rather than read it as one that does nothing (spec/library.md \"Application\").",
        reference: Reference::Rust,
    },
    CodeRow {
        code: "MDT-E1710",
        title: "Sub-program is not one of the envelope's shapes",
        explain: "When an envelope has `shapes [P, …]` (0.6), a lead's sub-program's one workflow is an application of a pattern the list names, `workflow W = P<…>(…)` with its caps and budget, and the name means what it means in the program the envelope belongs to: the same pattern of the same module. A workflow written out, an application of a pattern the list does not name, and a pattern of another module under a listed name are refused. The fact `problem` says which (`not_an_application`, `not_listed`, `other_definition`). Its containment in the envelope is proven over the expansion, as every other check. Returned to the lead, never to the run, as E1705 (spec/library.md \"shapes\").",
        reference: Reference::Rust,
    },
    CodeRow {
        code: "MDT-E1711",
        title: "Shape is not a pattern",
        explain: "Every name an envelope's `shapes` lists (0.6) is a pattern the program defines, or one a `use` list brings from a module the check is given or from a library (`std.patterns` among them). A name that names no definition, or a definition of another kind, is refused at the name; the facts name the workflow, the shape and, when it is one, the kind and the module. A list that is empty or names a pattern twice is refused when it is read (E0104 in IR, E0101 or E0121 in the text) (spec/library.md \"shapes\").",
        reference: Reference::Rust,
    },
    // The codes of 0.7 (`CODES_0_7`), after those of 0.6, in the order they were added.
    CodeRow {
        code: "MDT-E1509",
        title: "Criterion method name reserved",
        explain: "A criterion of a contract of 0.7 whose verifier's callee path is `verify` or `waiver`, alone or as one of the parts joined by `and`: those two method names are the runtime's own, under which it writes its own evidence records, and the runtime refuses such a package at load (`reserved_method`). A program of 0.6 keeps the refusal at load only (spec/attention.md \"Static rules\").",
        reference: Reference::Rust,
    },
    CodeRow {
        code: "MDT-E1901",
        title: "Stage out of place",
        explain: "A `stage` (0.7) marks the top level of a workflow's body or of a pattern's body, and nothing else: one in a block, a branch, a loop, a map's body, a `par`, a function, an agent's skill, a handler, a test or any other place is refused at the stage. The fact `place` says where it stands (`nested` inside a workflow's or a pattern's body, or the kind of what holds it) (spec/attention.md \"`stage`\").",
        reference: Reference::Rust,
    },
    CodeRow {
        code: "MDT-E1902",
        title: "Malformed stage list",
        explain: "The stages of one body (0.7) have names of their own, the body starts with one when it has any, each is followed by at least one statement, and the statement directly after one is not `on error`. Its title is constant text of 1 to 80 characters (Unicode scalar values, which the schema holds too) with no C0 or C1 control, format character (Cf), bidirectional control, line separator (U+2028) or paragraph separator (U+2029), since a person reads it on one line of an approval card. The fact `problem` says which rule (`duplicate`, `before_first`, `empty`, `on_error`, `title`, with `rule` `length`, `control`, `format` or `separator` for a title); a workflow that applies a pattern is held to them on its expansion (spec/attention.md \"`stage`\", \"Titles\").",
        reference: Reference::Rust,
    },
    CodeRow {
        code: "MDT-E1903",
        title: "Malformed report",
        explain: "A `report` (0.7) has a title that follows the title rules of a stage's (1 to 80 characters, no control, format, bidirectional, line or paragraph separator character), fields with names of their own (the text refuses two of one name as E0121, so this is the IR's), and in a pattern a role that is one of the pattern's role slots, which each application binds to a role of its own. The fact `problem` says which (`title`, with `rule` and `char`; `duplicate_field`, with `field`; `role`, with the pattern's role `slots`); a workflow that applies a pattern is held to them on its expansion (spec/attention.md \"`report`\", \"Titles\").",
        reference: Reference::Rust,
    },
    CodeRow {
        code: "MDT-E1904",
        title: "Report field not shown",
        explain: "A field of a `report` (0.7) is shown to a person on the strength of what the compiler says of it, so it is pure and of a type a person can read. Pure: literals, names, fields, lists, sets, text, operators, ranges, records and `switch`, and of calls only the built-in `len`; a delegation, spawn, await, inference, verification, effect, change set, map, plan, escalation, pause, `try`, block, `human.*` call, tool call, function call or any other call is refused at the part that holds it (`problem: \"impure\"`, `what`, `callee`). Its type is `Int`, `Dec`, `Bool`, `Text`, `Money`, `Duration`, `Time`, an enum, an `Option` or a `List` of one of these, or a record of these one level deep, each optionally inside `Verified`, `Inferred` or `Untrusted`; any other type, or one the check does not know, is refused at the field (`problem: \"type\"`, `type`) (spec/attention.md \"What a field may be\").",
        reference: Reference::Rust,
    },
    CodeRow {
        code: "MDT-E1905",
        title: "Report out of place",
        explain: "A `report` (0.7) stands in the body of a workflow or of a pattern, where what it shows is shown a known number of times: not in a map's body, a loop without `max_iter`, a function, an `on error`, `on unmet` or `on budget_exceeded` handler, a test or any other place, and not directly before an `on error`, which would handle the statement before the report. The fact `place` says where it stands. A `report` or a `stage` written in a lead's sub-program is E1705 instead, with the fact `construct`; a sub-program that applies a shape its envelope lists has the pattern's (spec/attention.md \"`report`\", \"Sub-programs and amendments\").",
        reference: Reference::Rust,
    },
    CodeRow {
        code: "MDT-E1609",
        title: "Module of a newer language",
        explain: "A program of 0.6 or later reads no module written in a newer language than its own: a `use` of such a module (one given to the check, one of a library, or the built-in `std.patterns` 2.0.0, which is of 0.7) is refused at the `use`, and a lock that pins a library written in a newer language (a 0.6 program's lock that pins `std.patterns` 2.0.0) is refused at the pin. Pin a version of the program's language, or write the program in the newer one. A program of 0.1 to 0.5 that imports a module of 0.6 or later is E1603 (spec/attention.md \"A newer module (E1609)\").",
        reference: Reference::Rust,
    },
    CodeRow {
        code: "MDT-E1906",
        title: "Attention above asks",
        explain: "A workflow of 0.7 whose budget, or whose envelope's, declares `asks: n` can put no more than n questions to people in one run, as the compiler counts them before any run (the attention bound): an approval a contract's criterion asks, `human.ask`, every `escalate`, a `pause` without `then`, the five escalations of `supervise escalate`, an effect the program hands to a person, each member and the approver of a change set, the owner's gate of an action that may carry a governance-class file, a review and its escalation. A sequence and the branches of a `par` add up, `if` and `switch` take the larger branch, a loop multiplies by its `max_iter`, a function's questions count at each call. The diagnostic is at the `asks`, with the workflow, the declared `asks`, the total and each role's count; a workflow that applies a pattern is counted on its expansion (spec/attention.md \"The attention bound\").",
        reference: Reference::Rust,
    },
    CodeRow {
        code: "MDT-E1907",
        title: "Attention without a bound",
        explain: "A workflow of 0.7 that declares `asks` has every question where the bound can count it: not in a loop without `max_iter`, and not in what a cycle of calls reaches, through a function that calls itself or through a contract whose `require`, criteria or verifiers' arguments call a function that verifies against it again (also E0502). The diagnostic is at the question, with the workflow, its kind and why it cannot be counted (`why`: `loop`, `recursion`, `overflow`). A workflow that declares no `asks` may ask without a bound; its attention facts say the total is unbounded (spec/attention.md \"The algebra\").",
        reference: Reference::Rust,
    },
    CodeRow {
        code: "MDT-E1908",
        title: "asks out of place",
        explain: "`asks` (0.7) bounds the questions a whole run may put to people, so it is a field of a workflow's budget or of an envelope's, and of no other: one in an agent's, a skill's, a function's, a delegation's, a map's or a plan's budget is refused at the field, with the definition and the place (`place`: `agent`, `skill`, `fn`, `delegate`, `map`, `plan`, …). A sub-program's questions come out of what is left of the run's `asks`, which its admission reserves (E1706) (spec/attention.md \"`asks`\").",
        reference: Reference::Rust,
    },
    CodeRow {
        code: "MDT-E1910",
        title: "Owner misplaced or missing",
        explain: "`owner r` (0.7) names the role that approves the card of a workflow without an envelope and signs its promotions. A workflow written out with an envelope writes none, since its envelope's `owner` has that place: one written beside an envelope is refused at the `owner` (`problem: \"with_envelope\"`); a workflow that applies a pattern has no envelope at all (E1307). With a lock whose `promotion` is `\"required\"`, every workflow of the program has an `owner` or an envelope, since nobody could promote one with neither: such a workflow is refused at itself (`problem: \"no_owner\"`). Facts: `workflow`, `problem`, and beside an envelope the role the `owner` names (`owner`) (spec/attention.md \"`owner`\").",
        reference: Reference::Rust,
    },
    CodeRow {
        code: "MDT-E1911",
        title: "Lock field of a newer language",
        explain: "`role_classes` and `promotion` in a lock of format 0.7 are read by a run of a program of mandate/0.7 or later: it masks each value above a role's class and climbs the promotion ladder. A run of an older program masks nothing and climbs no ladder, so in a lock packaged with one the field would not apply, and a field that silently does not apply misleads whoever reads the lock, so it is refused, at the field, as E1803 refuses `isolation` and `egress` for a program before 0.5. Write the program in mandate/0.7, or take the field out. Facts: `field`, `language` (spec/attention.md \"Lock 0.7\").",
        reference: Reference::Rust,
    },
    CodeRow {
        code: "MDT-E1909",
        title: "Role shown data above its class",
        explain: "With a lock, a role of a program of 0.7 may be shown data up to its class in the lock's `role_classes` (`internal` for a role it does not name), since nobody can decide on, or be told, what they may not see. Each place a workflow shows a role data is held to that class, at the class the attention facts give it: a question asked of the role (an approval a `verify` asks, `human.ask`, `escalate`, the escalations of `supervise escalate`, a review, an effect or a change set the program hands to it, the owner's gate of a governance-class file, a question of the `on budget_exceeded` handler), the role a review escalates to, a `plan`'s amendment request to the envelope's owner, and each field of a report to the role. Data above the class is refused at the place (the `verify`, the question, the field's value; at the application for one a pattern's expansion brings). Raise the role's class in the lock, or show it less; the runtime masks such data as well. A pause, and the notification of a budget run out, show no data. A lead's sub-program is held to its parent's lock's classes at admission when its caller passes them. Facts: `workflow`, `role`, `class` (the role's), `shown`, `site` (the kind of question, `plan` or `report`), `only`, `field` (spec/attention.md \"Lock 0.7\").",
        reference: Reference::Rust,
    },
    // The codes of 0.8 (`CODES_0_8`), after those of 0.7, in the order they were added.
    CodeRow {
        code: "MDT-E0240",
        title: "A model's output opens the way to a critical effect",
        explain: "In a program of 0.8 a model's own statement cannot open the way to a critical effect. The checks follow each workflow as the run executes it, through every function, contract and pattern it reaches, and know where a model's output can be (its trace). They refuse: a `verify` that reads a model's output against a contract whose criterion a person may waive, unless that criterion is independent (`reason: \"waivable_criterion\"`, at the `verify`, with `contract` and `criterion`); an argument read with `peek` handed to a critical effect (`reason: \"peeked_argument\"`, at the argument, with `effect`); a `verify` that reads a model's output, whose contract has no independent criterion there and which asks a person when it is not met (`reason: \"ungrounded_verify\"`); and a critical effect that can run after a branch on a model's output without a person being asked in between (`reason`: `branch`, `loop` or `early_return`, at the effect, with `effect` and `decision`). A place in a definition of another module is reported where the program reaches it, with `definition`, `module` and `at` (spec/assurance.md, G2).",
        reference: Reference::Rust,
    },
];

/// The row of `code` (`MDT-E0103`), when the table has one.
#[must_use]
pub fn lookup(code: &str) -> Option<&'static CodeRow> {
    CODES.iter().find(|row| row.code == code)
}

/// The rows, in the table's order.
pub fn iter() -> impl Iterator<Item = &'static CodeRow> {
    CODES.iter()
}

/// The codes language 0.7 adds (spec/attention.md), in the order they were
/// added: each is a row of [`CODES`] whose reference is [`Reference::Rust`].
/// A slice of 0.7 that adds a code lists it here, and the gates of 0.7 hold
/// it to a conformance case of 0.7 that expects it; a code of the Rust that
/// is not listed is of 0.6, and is held to a case of 0.6.
pub const CODES_0_7: &[&str] = &[
    "MDT-E1509",
    "MDT-E1901",
    "MDT-E1902",
    "MDT-E1903",
    "MDT-E1904",
    "MDT-E1905",
    "MDT-E1609",
    "MDT-E1906",
    "MDT-E1907",
    "MDT-E1908",
    "MDT-E1910",
    "MDT-E1911",
    "MDT-E1909",
];

/// The codes language 0.8 adds (spec/assurance.md), in the order they were
/// added: each is a row of [`CODES`] whose reference is [`Reference::Rust`],
/// after those of [`CODES_0_7`], held to a conformance case of 0.8 that
/// expects it.
pub const CODES_0_8: &[&str] = &["MDT-E0240"];

impl CodeRow {
    /// The language version that added the code, for a row of the Rust
    /// compiler: 0.8 when [`CODES_0_8`] lists it, 0.7 when [`CODES_0_7`]
    /// does, else 0.6. `None` for a row of the TypeScript's table, whose
    /// codes are of 0.1 to 0.5.
    #[must_use]
    pub fn since(&self) -> Option<Language> {
        match self.reference {
            Reference::TypeScript => None,
            Reference::Rust if CODES_0_8.contains(&self.code) => Some(Language::V0_8),
            Reference::Rust if CODES_0_7.contains(&self.code) => Some(Language::V0_7),
            Reference::Rust => Some(Language::V0_6),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{CODES, CODES_0_7, CODES_0_8, CodeRow, Reference, iter, lookup};
    use crate::tags::Language;

    #[test]
    fn rows_and_lookup() {
        assert!(!CODES.is_empty());
        assert_eq!(iter().count(), CODES.len());
        // A code is `MDT-` and a letter and four digits, once.
        for row in CODES {
            let rest = row.code.strip_prefix("MDT-").unwrap_or("");
            let mut chars = rest.chars();
            assert!(matches!(chars.next(), Some('E' | 'W')), "{}", row.code);
            let digits: Vec<char> = chars.collect();
            assert!(
                digits.len() == 4 && digits.iter().all(char::is_ascii_digit),
                "{}",
                row.code
            );
            assert!(
                !row.title.is_empty() && !row.explain.is_empty(),
                "{}",
                row.code
            );
            assert_eq!(
                CODES.iter().filter(|other| other.code == row.code).count(),
                1,
                "{} is twice in the table",
                row.code
            );
            assert_eq!(lookup(row.code), Some(row));
        }
        assert_eq!(
            lookup("MDT-E0101").map(|r| (r.title, r.reference)),
            Some(("Syntax error", Reference::TypeScript))
        );
        assert!(lookup("MDT-E9999").is_none());
        assert!(lookup("E0101").is_none());
    }

    /// The rows of the Rust compiler come after every row of the TypeScript
    /// table, so that the TypeScript's rows are a prefix of the table, in
    /// its order, whatever 0.6 adds.
    #[test]
    fn the_rows_of_the_rust_come_after_the_typescripts() {
        let first_rust = CODES
            .iter()
            .position(|r| r.reference == Reference::Rust)
            .unwrap_or(CODES.len());
        let (typescript, rust) = CODES.split_at(first_rust);
        assert!(
            typescript
                .iter()
                .all(|r| r.reference == Reference::TypeScript)
        );
        assert!(rust.iter().all(|r| r.reference == Reference::Rust));
        assert!(
            lookup("MDT-E1602").is_some_and(|r| r.reference == Reference::Rust),
            "the first codes of 0.6"
        );
    }

    /// Every code [`CODES_0_7`] lists is a row of the Rust, once; a row of
    /// the Rust is of 0.6 unless it is listed, and a row of the TypeScript
    /// is of neither.
    #[test]
    fn the_codes_of_0_7_are_rows_of_the_rust() {
        for code in CODES_0_7 {
            assert!(
                lookup(code).is_some_and(|r| r.reference == Reference::Rust),
                "{code} is listed as a code of 0.7 and is not a row of the Rust"
            );
            assert_eq!(
                CODES_0_7.iter().filter(|c| *c == code).count(),
                1,
                "{code} is listed twice"
            );
        }
        assert_eq!(
            lookup("MDT-E1602").and_then(CodeRow::since),
            Some(Language::V0_6)
        );
        assert_eq!(lookup("MDT-E0101").and_then(CodeRow::since), None);
        let made_up = CodeRow {
            code: "MDT-E1602",
            title: "",
            explain: "",
            reference: Reference::TypeScript,
        };
        assert_eq!(made_up.since(), None, "a row of the TypeScript");
    }

    /// Every code [`CODES_0_8`] lists is a row of the Rust, once, of 0.8,
    /// and the rows of 0.8 close the table.
    #[test]
    fn the_codes_of_0_8_are_rows_of_the_rust_at_the_end_of_the_table() {
        for code in CODES_0_8 {
            assert!(
                lookup(code).is_some_and(|r| r.reference == Reference::Rust),
                "{code} is listed as a code of 0.8 and is not a row of the Rust"
            );
            assert_eq!(CODES_0_8.iter().filter(|c| *c == code).count(), 1);
            assert_eq!(
                lookup(code).and_then(CodeRow::since),
                Some(Language::V0_8)
            );
        }
        let tail: Vec<&str> = CODES
            .iter()
            .skip(CODES.len().saturating_sub(CODES_0_8.len()))
            .map(|r| r.code)
            .collect();
        assert_eq!(tail, CODES_0_8);
    }
}
