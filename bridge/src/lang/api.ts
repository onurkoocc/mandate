import type { AgentDef, Budget, Def, Expr, LanguageVersion, Program, WorkflowDef } from "./ir.js";
import type { AcsTarget, AmendmentCheck, AmendmentInput, ArchitectureView, AuthorityContext, AuthorityView, Block, CapOptions, CapVal, CardView, Change, CheckOptions, CheckResult, CostView, DataClass, DenialReport, Diagnostic, DiffView, Doc, GovernanceKind, GrantDelegation, GrantInput, GrantOutput, HashDomain, InFlightOverlapInput, InFlightOverlapOutput, Json, KindedChange, Linked, LoadResult, Lock, MapScopesInput, MapScopesOutput, Modules, ModuleSource, NarrowInput, NarrowOutput, ParsedJson, PatchCheck, PatchOp, PatchResult, ProgramHashes, ProgramRef, Refusal, RequirementOptions, SandboxRequirement, SourceKind, Span, SubprogramCheck, SubprogramInput } from "./types.js";

// ── Reading and checking a program, its sub-programs and its amendments ─────────────────────────────────────────────

/** Reads source into IR and validates it against the schema. */
export declare function load(text: string, kind: SourceKind): LoadResult;

/**
 * Loads modules a program imports, such as a system model, and checks each
 * against the others. Keyed by the name each declares (`module …`); a name
 * given twice is refused.
 */
export declare function loadModules(sources: ModuleSource[]): {
  modules: Modules;
  problems: Array<{
    file: string;
    diagnostics: Diagnostic[];
  }>;
};

export declare function check(text: string, kind: SourceKind, opts?: CheckOptions): CheckResult;

/**
 * Applies `ops` to `program` against the hash they were written for
 * (patch/patch.ts), then checks the patched program with `modules`, so the
 * caller sees what it would be asked to fix next. Nothing is saved. The MCP
 * server's `mandate.apply_patch` answers with it, and 0.4's `check_program`
 * checks a lead's sub-program the same way (spec/envelope.md).
 */
export declare function checkPatch(program: Program, base: string, ops: PatchOp[], modules?: Modules): PatchCheck;

/**
 * Checks a lead's sub-program and whether it fits what is left of the
 * envelope (spec/envelope.md "The sub-program", INV-15). In order: the patch
 * applies to the skeleton of its number; it defines only what a sub-program
 * may (E1705); all of `check` passes, with every definition of the parent in
 * sight and its workflow under the parent's envelope; its claim fits `room`
 * (E1706). Nothing is saved and nothing runs.
 */
export declare function checkSubprogram(i: SubprogramInput): SubprogramCheck;

/**
 * Checks an amendment (spec/envelope.md "Amendments", N04): the run's
 * program with `envelope` in place of its workflow's own, and nothing else
 * changed. All of `check` passes on it, and the new envelope only widens the
 * old one (E1709). Nothing is saved and nothing runs.
 */
export declare function checkAmendment(i: AmendmentInput): AmendmentCheck;

/**
 * An admitted sub-program as the interpreter runs it: its own definitions
 * and all its parent sees. Never hashed.
 */
export declare function subprogramLinked(sub: Program, parent: Program, modules?: Modules): Program;

// ── Capabilities ────────────────────────────────────────────────────────────────────────────────────────────────────

/**
 * The capabilities an expression stands for: a named capability, a
 * constructor (including `component.*`), or `c.narrow(…)`. A narrowing whose
 * scope is not literal leaves the scope unknown, never the base's wider one.
 * The checker reports what cannot be evaluated; here it stands for nothing.
 */
export declare function capsOf(defs: Record<string, Def>, e: Expr, opts?: CapOptions, within?: ReadonlySet<string>): CapVal[];

export declare function showCap(c: CapVal): string;

// ── Roles ───────────────────────────────────────────────────────────────────────────────────────────────────────────

/** The roles the definitions name, each once, sorted. */
export declare function rolesNamed(defs: Record<string, Def>): string[];

// ── Sub-programs and leads ──────────────────────────────────────────────────────────────────────────────────────────

/**
 * The data class of what each `plan` of a program hands its lead, by the
 * plan's path: the class a sub-program of that lead has (`Claim.lead`). For
 * a program that passed the checks.
 */
export declare function leadClasses(program: Program, linked?: Record<string, Def>): Record<string, DataClass>;

/**
 * The module the runtime starts for sub-program `n` of a lead in module `parent`. Its hash is the `base` of the lead's
 * patch. It is written in its parent's language, and in 0.4 at least, where `plan` begins: so a sub-program reads
 * its parent's definitions as its parent does, a capability's `methods` from 0.5 included.
 */
export declare function skeleton(parent: string, n: number, language?: LanguageVersion): Program;

// ── Hashes ──────────────────────────────────────────────────────────────────────────────────────────────────────────

export declare function domainHash(domain: HashDomain, value: Json, version?: string): string;

/**
 * A package's hash (§3.5): the program's hash and the lock it is packaged
 * with (`packagedLock` in lock.ts). The runtime recomputes it at load, and
 * an envelope's approval is bound to it (spec/envelope.md "Approving an
 * envelope"). It is computed here and nowhere else, so the hash a card shows
 * a person is the hash the runtime runs.
 */
export declare function packageHash(programHash: string, lock: object): string;

export declare function hashProgram(program: Json): ProgramHashes;

// ── The IR ──────────────────────────────────────────────────────────────────────────────────────────────────────────

/**
 * What a workflow may do and spend: its envelope's `caps` and `budget` when it has an envelope, its
 * own otherwise. `at` is where they are written, under the workflow's definition.
 */
export declare function workflowBounds(d: WorkflowDef): {
  caps: Expr[];
  capsAt: string;
  budget?: Budget;
  budgetAt: string;
};

// ── JSON ────────────────────────────────────────────────────────────────────────────────────────────────────────────

export declare function canonicalize(value: Json): string;

export declare function parseStrictJson(text: string): {
  ok: true;
  value: ParsedJson;
} | {
  ok: false;
  diagnostics: Diagnostic[];
};

// ── The lock ────────────────────────────────────────────────────────────────────────────────────────────────────────

/**
 * The lock as a package carries it: without its format field. A program with
 * no lock file is packaged with no pins.
 */
export declare function packagedLock(lock: Lock | undefined): Lock;

/** Validates a parsed lock file against spec/lock.schema.json; E0140 for each problem. */
export declare function validateLock(value: unknown): Diagnostic[];

/** Model tiers a program's capabilities name, by the definition they appear in. */
export declare function modelTiers(program: Program): Set<string>;

/**
 * What the lock adds to sandbox requirements (spec/boundary.md "Lock 0.5"). Only a 0.5 program's requirement has
 * an isolation level and credentials, so a lock packaged with an earlier program that sets `isolation` or `egress`
 * would not apply, and is refused (E1803); `host` applies to every program. A credential is bound to an agent that
 * runs in the runtime's sandbox, for a host one of its net.https capabilities holds (E1802). `program` has its
 * imported definitions linked. Paths are into the lock.
 */
export declare function sandboxLockChecks(program: Program, lock: Lock): Diagnostic[];

/**
 * E1502: a decision in a 0.4 package is signed by a member, so every role the
 * package names is held by at least one (spec/envelope.md). `linked` is the
 * program's definitions with its imported modules loaded (modules.ts). A role
 * named only by an imported definition, such as the owner of an imported
 * component, counts, and is reported at the import that brings it in.
 */
export declare function roleLockChecks(program: Program, linked: {
  defs: Record<string, Def>;
  origin: Record<string, string>;
}, lock: Lock, spans?: Map<string, Span>): Diagnostic[];

// ── Modules ─────────────────────────────────────────────────────────────────────────────────────────────────────────

export declare function link(program: Program, modules?: Modules): Linked;

/** A program whose definitions are the linked ones: for checks, views and the interpreter, never for hashing. */
export declare function linkedProgram(program: Program, modules?: Modules): Program;

/** Names a definition refers to: types, variables, agents, contracts, effects, interfaces and components. */
export declare function references(d: Def): Set<string>;

// ── Patches ─────────────────────────────────────────────────────────────────────────────────────────────────────────

/**
 * `modules`: what the program imports (a system model), linked in as `check` links it, so the patched
 * program's names resolve against them (modules.ts).
 */
export declare function applyPatch(program: Program, base: string, ops: PatchOp[], modules?: Modules): PatchResult;

// ── Printing ────────────────────────────────────────────────────────────────────────────────────────────────────────

export declare function printProgram(p: Program): string;

// ── Governance-class files ──────────────────────────────────────────────────────────────────────────────────────────

/** The governance-class files among `files`, sorted, each with its kind. */
export declare function governanceFiles(files: Iterable<string>, extra?: readonly string[]): Array<{
  file: string;
  kind: GovernanceKind;
}>;

// ── The ACS target ──────────────────────────────────────────────────────────────────────────────────────────────────

/**
 * The ACS target of a checked program: one manifest and Rego bundle per local
 * agent. An agent whose rules cannot be written is left out with E0906:
 * a capability without a static scope, or a spend budget in a currency other
 * than USD, the only one ACS counts. W0907 names what the target does not carry.
 */
export declare function acsTarget(program: Program, modules?: Modules, lock?: Lock): AcsTarget;

// ── The Managed Agents binding ──────────────────────────────────────────────────────────────────────────────────────

/** The model tiers an agent may call, and the highest data class it may send them. */
export declare function agentModels(program: Program, agent: AgentDef): {
  tiers: string[];
  maxClass: DataClass;
};

/**
 * The checks a Managed Agents binding needs: every bound agent is a local
 * agent of the program with one model tier (E0903); the binding still matches
 * the lock's model and effort for that tier, so a changed lock needs a new
 * deployment (E0903); the lock's output limit is at least the executor's
 * ceiling, which the service cannot lower (E0904, K80); and no bound agent
 * may send its model data above `internal`, since the service keeps session
 * history and is not zero-retention (E0905, K46).
 */
export declare function bindingChecks(program: Program, lock: Lock, spans?: Map<string, Span>): Diagnostic[];

// ── The sandbox ─────────────────────────────────────────────────────────────────────────────────────────────────────

/**
 * The requirement for a set of capabilities, such as an agent's or a delegate's grant. With a language of 0.5
 * or later it has format 0.2; otherwise, or without options, it is format 0.1, byte for byte as before.
 */
export declare function requirementFor(subject: SandboxRequirement["subject"], caps: CapVal[], timeoutMs: number | null, opts?: RequirementOptions): SandboxRequirement;

/**
 * One requirement per local agent, keyed by agent name. Remote agents run
 * elsewhere and are bound over A2A, so they get none. The program should
 * already pass `check`. `lock` is the lock it is packaged with: a 0.5
 * program's requirement reads its isolation floors and credential bindings.
 */
export declare function sandboxRequirements(program: Program, modules?: Modules, lock?: Lock): Record<string, SandboxRequirement>;

/**
 * W0311 (§11.3, §12.2): what an agent's sandbox denied in learning mode, as
 * feedback on its policy. One warning per agent, access and resource. A
 * report made for another program is refused, since its agents' policies
 * may differ.
 */
export declare function denialDiagnostics(program: Program, report: DenialReport): Diagnostic[];

// ── Documents ───────────────────────────────────────────────────────────────────────────────────────────────────────

export declare function toMarkdown(doc: Doc): string;

export declare function toHtml(doc: Doc): string;

// ── Views, diffs and the card ───────────────────────────────────────────────────────────────────────────────────────

export declare function programRef(p: Program): ProgramRef;

export declare function architecture(program: Program): ArchitectureView;

export declare function authority(program: Program): AuthorityView;

export declare function cost(program: Program, lock?: Lock): CostView;

/**
 * What changed in a workflow's envelope, line by line: what the one `envelope_changed` of a diff stands for. The
 * owner who decides an amendment is shown these lines beside the hash they sign for (spec/envelope.md
 * "Amendments"). Nothing, when the workflow has no envelope on one side: then the envelope came or went whole.
 */
export declare function envelopeChanges(before: Program, after: Program, workflow: string, modules?: Modules): Change[];

/**
 * The governance changes from `before` to `after`, each with its kind: the semantic diff's, without the
 * locks' (a patch changes the program, not the lock). `mandate.apply_patch` reports these.
 */
export declare function governanceChanges(before: Program, after: Program, modules?: Modules): KindedChange[];

/** With `locks`, the people the two locks bind are compared too (lockDiff), and listed as governance changes. */
export declare function semanticDiff(before: Program, after: Program, locks?: {
  before?: Lock;
  after?: Lock;
}): DiffView;

/** The workflows of a program that have an envelope, sorted: the ones that have a card. */
export declare function envelopeWorkflows(program: Program): string[];

/**
 * The card of a workflow with an envelope: what a person reads before
 * approving it. Computed from the IR and the lock; `modules` are the modules
 * the program imports, so imported functions and capabilities are seen. The
 * package hash is the one the runtime checks at load and an approval is
 * signed for. Undefined for a workflow without an envelope, or no workflow.
 */
export declare function card(program: Program, workflow: string, opts?: {
  lock?: Lock;
  modules?: Modules;
}): CardView | undefined;

export declare function architectureBlocks(v: ArchitectureView): Block[];

export declare function authorityBlocks(v: AuthorityView): Block[];

/**
 * The program's views as one document, headed by the hash they show. With
 * `modules`, capabilities over components open into the imported system
 * model, which is shown too.
 */
export declare function programDoc(program: Program, lock?: Lock, modules?: Modules): Doc;

export declare function diffDoc(before: Program, after: Program, locks?: {
  before?: Lock;
  after?: Lock;
}): Doc;

/** The card as a document, headed by the package hash an approval binds to. Undefined as `card` is. */
export declare function cardDoc(program: Program, workflow: string, opts?: {
  lock?: Lock;
  modules?: Modules;
}): Doc | undefined;

// ── The run-time authority decisions ────────────────────────────────────────────────────────────────────────────────

/**
 * What the capabilities in force grant (C2, §9.1; spec/envelope.md "map"): what is available in a context, or what
 * a delegation is granted in it. Replaces the interpreter's `available` and `grants`.
 *
 * With `delegation: null`: `{ available }`, avail(ctx) as above (`context.handed` is not read). The interpreter
 * reads the model tiers in it (one tier among them is a model call's), in no particular order.
 *
 * With a delegation, avail = avail(ctx), and a capability c is inside when some member a of avail covers it
 * (covers(a, c)):
 *
 * 1. Each member of `own`, in order: the first that is not inside is refused, with
 *    `{ refused: { tag: "PolicyDenied", args: [{ reason: "outside_authority", delegate: agent, capability: show(g) }] } }`.
 * 2. out = the members of `held` that are inside, in their order: inside avail, which inside a map is what the
 *    item was given, not the workflow's `bounds`.
 * 3. given = `own`, then the members k of `context.handed` (in order) whose `ctor` no member of `own` has and that
 *    the agent holds at least as widely: `remote`, or covers(h, k) for some member h of `held`.
 * 4. When given is not empty: out = the members of out whose `ctor` no member of given has, then given. So a held
 *    capability of a kind the map hands is replaced by what is handed, even one that is narrower.
 * 5. `{ granted: out }`, sorted by key, where the key of c is the JSON text (as JSON.stringify writes it, with no
 *    space and with its escapes) of `{"ctor":c.ctor}`, or of `{"ctor":c.ctor,"scope":c.scope}` when c's scope is
 *    present, an empty one included (`{"ctor":"fs.write","scope":[]}`). Keys compare as whole strings by UTF-16
 *    code unit, not item by item, not by UTF-8 byte or code point. Members with the same key keep their order
 *    among themselves: the comparator answers "equal" for them, and Array.prototype.sort is stable (ECMAScript
 *    2019), so a port must use a stable sort (the cases hold it to this, beyond the length at which an engine stops
 *    sorting by insertion). The order carries meaning: the interpreter derives the delegation's sandbox requirement
 *    and its agent loop's tier from it.
 *
 * Nothing is de-duplicated: a capability held, given or handed twice is granted twice. The capability values in
 * the output are those of the input, unchanged, every member kept.
 */
export declare function grant(input: { context: AuthorityContext; delegation: null }): { available: CapVal[] };

export declare function grant(input: { context: AuthorityContext; delegation: GrantDelegation }): { granted: CapVal[] } | { refused: Refusal };

export declare function grant(input: GrantInput): GrantOutput;

/**
 * `c.narrow(v…)` with a value known only at run time (C3, K68): c with the scope the values name, held to c. The
 * checker bounded it without knowing the values. Replaces the interpreter's `capsAt` for one base; what is not such
 * a narrowing, or narrows a capability that stands for several, is what the compiler reads it as statically.
 *
 * Each argument i in order, and each item s of it (its members when it is a list, else the argument itself), in
 * order, the first problem met deciding; "files" is whether `base.ctor` starts with "fs." (the dot included):
 *
 * 1. s not a string: `{ notText: i }`. The interpreter raises its `bad_scope` violation for argument i. A list is
 *    opened one level only: a list inside a list is a member that is not a string, and so is null. This is decided
 *    while `complete` is false too, as soon as the argument is there.
 * 2. files, and s holds `\`, `:` or the NUL character anywhere, absolute or relative: refused, with
 *    `{ refused: { tag: "PolicyDenied", args: [{ reason: "outside_capability", capability: show(base), requested: [s] }] } }`.
 *    A host may read such a path another way than `within` does. Also decided while `complete` is false.
 * 3. files, s does not start with "/" and `base.scope` is present (an empty one included): for each item b of
 *    `base.scope` in order, b without its trailing "/"s, then "/", then s, is added to the scope; under an empty
 *    base scope nothing is added. Otherwise s is added as it is (a relative s under a base without a scope stays
 *    relative, and so does any s of a constructor that is not "fs.").
 *
 * Then, with `complete: false`, `{ partial: true }`: nothing else is decided, `within` included. With `complete:
 * true`: when the scope is not within(base.ctor, scope, base.scope), refused with
 * `{ refused: { tag: "PolicyDenied", args: [{ reason: "outside_capability", capability: show(base), requested: scope }] } }`;
 * otherwise `{ caps: [n] }`, where n is `base` with every member kept, `scope` the scope (in the order above) and
 * `name` `<base.name>.narrow`, or `<base.ctor>.narrow` when `name` is absent (an empty name is kept, giving
 * ".narrow"). Its members are in the order of `{ ...base, scope, name }`: base's, in their order, `scope` and
 * `name` where base has them, and after them, in that order, those base does not have.
 */
export declare function narrow(input: NarrowInput): NarrowOutput;

/**
 * The items of `map x in xs with caps K … { body }` before any is dispatched (spec/envelope.md "map", N03, C5): what
 * each item is handed, whether it lies inside the context, and, with `par > 1`, whether two items write the same
 * place. Replaces the interpreter's item loop of `map` and its overlap check.
 *
 * avail = avail(context). Each item i in order, with g = items[i]:
 *
 * 1. Each member c of g in order: when no member a of avail covers it (covers(a, c)), refused with
 *    `{ refused: { tag: "PolicyDenied", args: [{ reason: "outside_authority", map, item: i, capability: show(c) }] } }`.
 *    Every item given is checked, with `complete` false or true, the earlier items again included: the first
 *    item, in order, with a member outside decides.
 * 2. Its scopes: null when g is empty (the item stands in the map's context). Otherwise `given` is
 *    `context.given` with g appended, and `handed` is the members of `context.handed` whose `ctor` no member of g
 *    has, in order, then g.
 * 3. Its writes: the members of g whose `write` is truthy, in order.
 *
 * Then, with `complete: false`, `{ partial: true }`. With `complete: true` and `par > 1`: the first pair, for i
 * ascending, then j > i ascending, then a over item i's writes in order, where some member of item j's writes
 * overlaps a (overlap(a, b), b the first such), is refused with
 * `{ refused: { tag: "Rejected", args: ["overlapping_scopes", { map, items: [i, j], left: show(a), right: show(b) }] } }`.
 * Otherwise `{ items, writes }`: each item's scopes and writes, in the order of `items`. Two maps that are not
 * nested (on two branches of a `par`, say) are never compared with each other.
 */
export declare function mapScopes(input: MapScopesInput): MapScopesOutput;

/**
 * C5 across the run, for a map: whether an item writes where a sub-program in flight may write. Replaces the
 * decision in the interpreter's `besidePrograms`; the interpreter keeps what is not one: the journal, which
 * records a refusal so that a resumed run and a replay read it, and a map the journal shows started, which is let
 * through when the run comes to it again.
 *
 * A sub-program whose command c is such that `map` starts with c + "/" is the one the map runs inside, and is left
 * out; one whose command equals `map`, or is a prefix of it without the "/", is not. The members of `writes` and
 * of a sub-program's writes are compared with overlap, which reads their `write` too: a member whose `write` is
 * not truthy overlaps nothing. Over the others: the first, for item i in order, then a over its writes in order,
 * then each sub-program p in order, where some member of p's writes overlaps a (overlap(a, b), b the first such),
 * gives `{ overlap: { tag: "Rejected", args: ["overlapping_scopes", { map, items: [i], left: show(a), right: show(b), program: p.command }] } }`,
 * the refusal the interpreter raises. None gives `{ overlap: null }`.
 */
export declare function inFlightOverlap(input: InFlightOverlapInput): InFlightOverlapOutput;
