// An operation whose pull request or merge exists on GitHub is never recorded
// as rejected in a run of 0.8 (§8.9): the first request took effect and its
// answer was lost, a reconciliation did not see it yet, and the request sent
// again is refused. A run of 0.1 to 0.7 records what it did before.

import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { Lock } from "@mandate/bridge";
import { afterAll, beforeAll, describe, expect, it } from "vitest";
import type { AuthorizationContext, PreparedAction, ToolAdapter } from "../src/adapters.js";
import { payloadOf, signDecision } from "../src/decisions.js";
import { EvidenceSigner, TrustedKeys } from "../src/evidence.js";
import { GitHubMerges } from "../src/github-merge.js";
import { GitHubPullRequests } from "../src/github.js";
import type { RunRow } from "../src/journal.js";
import { baseOf, type WorkerChecker } from "../src/plan.js";
import { Crash } from "../src/signals.js";
import { SimTool, toolUse } from "../src/sim.js";
import { isObj, type Obj } from "../src/values.js";
import { FakeGitHub, fakeGitHubs } from "./fake-github.js";
import { BUG, FIXBUG, fixbugAgents, waitOf } from "./fixbug.js";
import { closeAll, planChecker, world, type World } from "./helpers.js";
import { commenting, finish, MODULE, ops, planned, program, run as runPlan } from "./planning.js";

const REPO = "company/backend";
const workdir = mkdtempSync(join(tmpdir(), "mandate-gh-rejected-"));
mkdirSync(join(workdir, "src"), { recursive: true });
writeFileSync(join(workdir, "src", "a.ts"), "export const a = 2;\n");
let checker: WorkerChecker;
beforeAll(async () => {
  checker = await planChecker();
}, 60_000);
afterAll(async () => {
  rmSync(workdir, { recursive: true, force: true });
  await checker.close();
  await closeAll();
});

const AUTH = { authorizationId: "auth-1", decidedBy: "carol" } as AuthorizationContext;
const OP = "run-1/op-1";
const artifacts = [{ path: "src/a.ts", content: new TextEncoder().encode("export const a = 2;\n") }];
const OPEN = { effect: "git.open_pr", params: [{ issue: { id: "7" }, patch: { files: ["src/a.ts"] } }], actionDigest: "sha256:made-up", operationKey: OP, artifacts } as unknown as PreparedAction;
const MERGE = { effect: "git.merge", params: [{ component: "core", repo: REPO, root: workdir }, { files: ["src/a.ts"] }], actionDigest: "sha256:made-up", operationKey: OP, artifacts } as unknown as PreparedAction;

// What a run of 0.8 tells the adapters. A run of 0.1 to 0.7 tells them nothing.
const FIRST = { before: false };
const AGAIN = { before: true };

/** What the next lookups of pull requests answer: a status, or a list or a pull request that is behind. */
type Lookup = "behind" | 401 | 403 | 404;

const refusal = (status: number): Response => new Response(JSON.stringify({ message: "made-up refusal" }), { status });

function github(): { gh: FakeGitHub; lookups: Lookup[]; fetch: typeof fetch } {
  const gh = new FakeGitHub(REPO);
  const lookups: Lookup[] = [];
  const answer = (async (url: string | URL | Request, init?: RequestInit) => {
    const path = new URL(String(url)).pathname;
    const lookup = (init?.method ?? "GET") === "GET" && path.endsWith("/pulls") ? lookups.shift() : undefined;
    if (lookup === undefined) return gh.fetch(url, init);
    if (lookup === "behind") return new Response("[]", { status: 200 });
    return refusal(lookup);
  }) as typeof fetch;
  return { gh, lookups, fetch: answer };
}

/** `inner`, with the pull requests it shows by number as they were before they were merged once `on()` says so. */
const unmerged = (inner: typeof fetch, on: () => boolean): typeof fetch =>
  (async (url: string | URL | Request, init?: RequestInit) => {
    const res = await inner(url, init);
    if (!on() || (init?.method ?? "GET") !== "GET" || !/\/pulls\/\d+$/.test(String(url))) return res;
    return new Response(JSON.stringify({ ...((await res.json()) as object), merged: false, state: "open" }), { status: 200 });
  }) as typeof fetch;

/** `inner`, with every request `refused` matches refused with `status` before it reaches GitHub. */
const refusing = (inner: typeof fetch, refused: (method: string, path: string) => boolean, status: number): typeof fetch =>
  (async (url: string | URL | Request, init?: RequestInit) => (refused(init?.method ?? "GET", new URL(String(url)).pathname) ? refusal(status) : inner(url, init))) as typeof fetch;

const opening = (method: string, path: string): boolean => method === "POST" && path.endsWith("/pulls");
const merging = (method: string, path: string): boolean => method === "PUT" && path.endsWith("/merge");

const opener = (f: typeof fetch): ToolAdapter => new GitHubPullRequests({ token: "made-up", repo: REPO, workdir, fetch: f });
const merger = (f: typeof fetch): ToolAdapter => new GitHubMerges({ token: "made-up", repos: [REPO], fetch: f });

const SEQUENCES: Array<[string, Lookup[]]> = [
  ["401 on the first lookup", [401]],
  ["403 on the first lookup", [403]],
  ["404 on the first lookup", [404]],
  ["422 on create, then 403 on the lookup", ["behind", 403]],
  ["422 on create, then a list still behind", ["behind", "behind"]],
];

/** A verified change opened as one pull request. It runs the same as a program of 0.7 and of 0.8. */
const source = (language: string): string => `mandate @ ${language}

module test.rejected @ 0.1

use std.{git}

role owner "Owner"

type Issue  = { id: Text }
type Patch  = { files: List<Text> }
type Change = { issue: Issue, patch: Patch }

capability PR = git.pr("company/backend")

contract Ready(c: Change) {
  accept named "The change names its files" by static len(c.patch.files) > 0
}

workflow Open(c: Change) -> Bool
  caps   PR
  budget { time: 1h }
{
  let ready = verify c against Ready(c)
  effect git.open_pr(ready) idempotent_by c.issue.id
  true
}
`;

const alice = EvidenceSigner.generate();
const LOCK = { modules: {}, members: { alice: { keys: [alice.keyId] } }, roles: { owner: ["alice"] }, role_classes: { owner: "restricted" } } as unknown as Lock;
const INPUT = { c: { issue: { id: "7" }, patch: { files: ["src/a.ts"] } } };

/** The program in `language` on a runtime whose pull requests go through `tool`, and what `tool` was told of earlier requests. */
async function opens(language: string, tool: ToolAdapter): Promise<{ w: World; told: unknown[][]; start: (runId: string) => Promise<RunRow> }> {
  const told: unknown[][] = [];
  const execute = tool.execute.bind(tool);
  tool.execute = (...a) => {
    told.push(a.slice(3));
    return execute(...a);
  };
  const w = await world(source(language), { lock: LOCK, decisions: { keys: new TrustedKeys([alice.publicKey]) } });
  w.adapters.tools["git.open_pr"] = tool;
  return { w, told, start: (runId) => w.rt.startRun({ pkg: w.pkg, workflow: "Open", input: INPUT, runId }) };
}

async function reconcile(w: World, signer: EvidenceSigner, runId: string, operation: string, member = "alice"): Promise<RunRow> {
  const signed = signDecision(signer, await w.rt.shown(runId, { reconcile: operation }), { kind: "reconcile", member, at: new Date(w.adapters.clock.now()), payload: payloadOf.reconcile(operation) });
  return w.rt.reconcileAction(runId, operation, signed);
}

/** One of SEQUENCES through a whole run: the request sent, its answer lost, the reconciliation behind, the request sent again. */
async function sequence(language: string, runId: string, again: Lookup[]) {
  const { gh, lookups, fetch } = github();
  gh.pullFaults.push("lose_response");
  const { w, told, start } = await opens(language, opener(fetch));
  await start(runId);
  const [lost] = await w.rt.journal.actions(runId);
  expect(lost!.state).toBe("unknown_outcome");
  expect(gh.pulls).toHaveLength(1);
  lookups.push("behind", ...again);
  const run = await reconcile(w, alice, runId, lost!.operation_key);
  const [action] = await w.rt.journal.actions(runId);
  expect(lookups).toHaveLength(0);
  expect(gh.pulls).toHaveLength(1);
  return { w, run, action: action!, told };
}

/** The refusal that ends a sequence as GitHub gave it, and nothing beside it: of the lookup, or of the create when the lookup showed nothing. */
function asGiven(again: Lookup[]): RegExp {
  const last = again.at(-1)!;
  return last === "behind" ? /^POST .*\/pulls: HTTP 422 A pull request already exists$/ : new RegExp(`^GET .*/pulls\\?.*: HTTP ${last} made-up refusal$`);
}

describe("git.open_pr sent again after a lost response", () => {
  it.each(SEQUENCES)("adapter: %s", async (_name, again) => {
    const { gh, lookups, fetch } = github();
    const adapter = opener(fetch);
    gh.pullFaults.push("lose_response");
    expect(await adapter.execute(OPEN, AUTH, OP, FIRST)).toHaveProperty("unknown");
    expect(gh.pulls).toHaveLength(1);
    lookups.push("behind");
    expect(await adapter.reconcile(OP)).toHaveProperty("notApplied");
    lookups.push(...again);
    const second = await adapter.execute(OPEN, AUTH, OP, AGAIN);
    expect(lookups).toHaveLength(0);
    expect(gh.pulls).toHaveLength(1);
    expect(second).not.toHaveProperty("rejected");
    expect(second).toHaveProperty("unknown");
  });

  it.each(SEQUENCES)("run: %s", async (_name, again) => {
    const { w, run, action, told } = await sequence("0.8", `again-${SEQUENCES.findIndex((s) => s[1] === again)}`, again);
    expect({ run: run.state, action: action.state, detail: action.detail }).not.toMatchObject({ action: "rejected" });
    expect({ run: run.state, action: action.state }).toEqual({ run: "attention_required", action: "unknown_outcome" });
    expect(told).toEqual([[FIRST], [AGAIN]]);
    // A person's reconciliation closes it once GitHub shows the pull request.
    expect((await reconcile(w, alice, run.run_id, action.operation_key)).state).toBe("succeeded");
    expect((await w.rt.journal.actions(run.run_id))[0]).toMatchObject({ state: "confirmed", receipt: { number: 1 } });
  });

  it.each(SEQUENCES)("a run of 0.7 is as it was: %s", async (_name, again) => {
    const { run, action, told } = await sequence("0.7", `old-${SEQUENCES.findIndex((s) => s[1] === again)}`, again);
    expect({ run: run.state, action: action.state, detail: action.detail }).toEqual({ run: "failed", action: "rejected", detail: expect.stringMatching(asGiven(again)) });
    expect(told).toEqual([[], []]);
  });

  it.each(SEQUENCES)("FixBug, a run of 0.2, is as it was: %s", async (_name, again) => {
    expect(FIXBUG).toMatch(/^mandate @ 0\.2$/m);
    const { gh, lookups, fetch } = github();
    gh.pullFaults.push("lose_response");
    const w = await world(FIXBUG, { agents: fixbugAgents() });
    w.adapters.tools["git.open_pr"] = opener(fetch);
    const runId = `fixbug-${SEQUENCES.findIndex((s) => s[1] === again)}`;
    const waiting = await w.rt.startRun({ pkg: w.pkg, workflow: "FixBug", input: BUG, runId });
    const wait = waitOf(waiting.waiting);
    await w.rt.decideAction(runId, { sender: "carol", messageId: "a1" }, { commandId: wait.command, revision: waiting.revision, digest: String(wait.request["subject_digest"]), approve: true, by: "carol" });
    const [lost] = await w.rt.journal.actions(runId);
    expect(lost!.state).toBe("unknown_outcome");
    expect(gh.pulls).toHaveLength(1);
    lookups.push("behind", ...again);
    const run = await w.rt.reconcileAction(runId, lost!.operation_key);
    const [action] = await w.rt.journal.actions(runId);
    expect(lookups).toHaveLength(0);
    expect(gh.pulls).toHaveLength(1);
    expect({ run: run.state, action: action!.state, detail: action!.detail }).toEqual({ run: "failed", action: "rejected", detail: expect.stringMatching(asGiven(again)) });
  });

  it("adapter: the reconciliation was right, and the first request took effect after it", async () => {
    const { gh, lookups, fetch } = github();
    let late: (() => Promise<Response>) | undefined;
    const slow = (async (url: string | URL | Request, init?: RequestInit) => {
      if (init?.method !== "POST" || !String(url).endsWith("/pulls") || late) return fetch(url, init);
      late = () => gh.fetch(url, init);
      throw new TypeError("fetch failed: the connection closed after the request was sent");
    }) as typeof globalThis.fetch;
    const adapter = opener(slow);
    expect(await adapter.execute(OPEN, AUTH, OP, FIRST)).toHaveProperty("unknown");
    expect(gh.pulls).toHaveLength(0);
    expect(await adapter.reconcile(OP)).toHaveProperty("notApplied");
    await late!();
    expect(gh.pulls).toHaveLength(1);
    lookups.push(403);
    expect(await adapter.execute(OPEN, AUTH, OP, AGAIN)).not.toHaveProperty("rejected");
  });

  it("adapter: a pull request found after a 422 is accepted, whatever the adapter was told", async () => {
    for (const sent of [undefined, FIRST, AGAIN]) {
      const { gh, lookups, fetch } = github();
      const adapter = opener(fetch);
      gh.pullFaults.push("lose_response");
      await adapter.execute(OPEN, AUTH, OP, FIRST);
      lookups.push("behind");
      expect(await adapter.execute(OPEN, AUTH, OP, sent)).toMatchObject({ confirmed: { number: 1 } });
    }
  });

  it("adapter: what was said of earlier requests and is no plain `false` counts as sent before", async () => {
    const { lookups, fetch } = github();
    lookups.push(403);
    expect(await opener(fetch).execute(OPEN, AUTH, OP, {} as never)).toHaveProperty("unknown");
  });
});

describe("git.open_pr refused on its first request", () => {
  it.each([401, 403, 404, 422])("adapter: a definite %s is rejected, told or not", async (status) => {
    for (const sent of [undefined, FIRST]) {
      const { gh, fetch } = github();
      expect(await opener(refusing(fetch, opening, status)).execute(OPEN, AUTH, OP, sent)).toEqual({ rejected: expect.stringMatching(new RegExp(`/pulls: HTTP ${status} made-up refusal$`)) });
      expect(gh.pulls).toHaveLength(0);
    }
  });

  it.each([401, 403, 404] as const)("adapter: a %s on the lookup after a 422 leaves it unknown in 0.8, and rejects it before", async (status) => {
    const outcome = (sent: typeof FIRST | undefined) => {
      const { lookups, fetch } = github();
      lookups.push("behind", status);
      return opener(refusing(fetch, opening, 422)).execute(OPEN, AUTH, OP, sent);
    };
    expect(await outcome(FIRST)).toEqual({ unknown: expect.stringContaining(`HTTP ${status}`) });
    expect(await outcome(undefined)).toEqual({ rejected: expect.stringContaining(`HTTP ${status}`) });
  });

  it.each(["0.7", "0.8"])("run of %s: a definite 403 is rejected", async (language) => {
    const { gh, fetch } = github();
    const { w, start } = await opens(language, opener(refusing(fetch, opening, 403)));
    const runId = `first-${language}`;
    expect((await start(runId)).state).toBe("failed");
    expect((await w.rt.journal.actions(runId))[0]).toMatchObject({ state: "rejected", detail: expect.stringMatching(/HTTP 403 made-up refusal$/) });
    expect(gh.pulls).toHaveLength(0);
  });
});

describe("git.merge sent again after a lost response", () => {
  it.each([401, 403, 404] as const)("adapter: %s on the first lookup", async (status) => {
    const { gh, lookups, fetch } = github();
    const adapter = merger(fetch);
    gh.mergeFaults.push("lose_response");
    expect(await adapter.execute(MERGE, AUTH, OP, FIRST)).toHaveProperty("unknown");
    expect(gh.pulls[0]!.merged).toBe(true);
    lookups.push("behind");
    expect(await adapter.reconcile(OP)).toHaveProperty("notApplied");
    lookups.push(status);
    expect(await adapter.execute(MERGE, AUTH, OP, AGAIN)).not.toHaveProperty("rejected");
  });

  it("adapter: 405 on the merge of a pull request already merged", async () => {
    const { gh, fetch } = github();
    let behind = false;
    const adapter = merger(unmerged(fetch, () => behind));
    gh.mergeFaults.push("lose_response");
    expect(await adapter.execute(MERGE, AUTH, OP, FIRST)).toHaveProperty("unknown");
    expect(gh.pulls[0]!.merged).toBe(true);
    behind = true;
    expect(await adapter.reconcile(OP)).toHaveProperty("notApplied");
    const second = await adapter.execute(MERGE, AUTH, OP, AGAIN);
    expect(second).not.toHaveProperty("rejected");
    expect(second).toEqual({ unknown: expect.stringContaining("HTTP 405") });
    // Untold, as in a run of 0.1 to 0.7: the refusal as it was.
    expect(await adapter.execute(MERGE, AUTH, OP)).toEqual({ rejected: "PUT company/backend/pulls/1/merge: HTTP 405 Pull Request is not mergeable" });
  });

  it("adapter: 422 on the pull request, then a lookup that is behind or refused", async () => {
    for (const last of ["behind", 403] as const) {
      const { gh, lookups, fetch } = github();
      const adapter = merger(fetch);
      gh.mergeFaults.push("lose_response");
      await adapter.execute(MERGE, AUTH, OP, FIRST);
      lookups.push("behind", last);
      expect(await adapter.execute(MERGE, AUTH, OP, AGAIN)).toHaveProperty("unknown");
      lookups.push("behind", last);
      expect(await adapter.execute(MERGE, AUTH, OP)).toHaveProperty("rejected");
      expect(lookups).toHaveLength(0);
      expect(gh.pulls).toHaveLength(1);
    }
  });

  it.each([405, 409])("adapter: a %s on the first request is rejected, told or not, and on a later one unknown in 0.8", async (status) => {
    const { fetch } = github();
    const adapter = merger(refusing(fetch, merging, status));
    for (const sent of [undefined, FIRST]) expect(await adapter.execute(MERGE, AUTH, OP, sent)).toEqual({ rejected: `PUT company/backend/pulls/1/merge: HTTP ${status} made-up refusal` });
    expect(await adapter.execute(MERGE, AUTH, OP, AGAIN)).toEqual({ unknown: expect.stringContaining(`HTTP ${status} made-up refusal`) });
  });

  it("adapter: a refused lookup after a 422 on the first request leaves it unknown in 0.8, and rejects it before", async () => {
    const outcome = (sent: typeof FIRST | undefined) => {
      const { lookups, fetch } = github();
      lookups.push("behind", 403);
      return merger(refusing(fetch, opening, 422)).execute(MERGE, AUTH, OP, sent);
    };
    expect(await outcome(FIRST)).toHaveProperty("unknown");
    expect(await outcome(undefined)).toHaveProperty("rejected");
  });
});

// Every way an action is sent, and what the adapter is told on it.
describe("whether an operation was sent before, in a run of 0.8", () => {
  it("a worker that died after the request: the request sent again is refused, and the outcome is unknown", async () => {
    const { gh, lookups, fetch } = github();
    const { w, told, start } = await opens("0.8", opener(fetch));
    w.faults.arm("after_execute", (i) => i.kind === "effect");
    await expect(start("died")).rejects.toBeInstanceOf(Crash);
    expect(gh.pulls).toHaveLength(1);
    lookups.push("behind", 403);
    const run = await w.rt.resume("died");
    expect(lookups).toHaveLength(0);
    expect(told).toEqual([[FIRST], [AGAIN]]);
    expect(run.state).toBe("attention_required");
    expect((await w.rt.journal.actions("died"))[0]).toMatchObject({ state: "unknown_outcome" });
  });

  it("a worker that died between the commit and the request: nobody can tell, so it counts as sent before", async () => {
    const { gh, fetch } = github();
    const { w, told, start } = await opens("0.8", opener(refusing(fetch, opening, 403)));
    w.faults.arm("after_commit", (i) => i.kind === "effect");
    await expect(start("between")).rejects.toBeInstanceOf(Crash);
    const run = await w.rt.resume("between");
    expect(told).toEqual([[AGAIN]]);
    expect(gh.pulls).toHaveLength(0);
    expect(run.state).toBe("attention_required");
    expect((await w.rt.journal.actions("between"))[0]).toMatchObject({ state: "unknown_outcome" });
  });

  it("an adapter that takes no fourth argument runs as before", async () => {
    const tool = new SimTool("git.open_pr", "reconcilable").then("reject");
    const { w, start } = await opens("0.8", tool);
    expect((await start("three")).state).toBe("failed");
    expect((await w.rt.journal.actions("three"))[0]).toMatchObject({ state: "rejected", detail: "refused by the remote system" });
  });

  it("a sub-program: the operation is told of by its parent's language, and a request sent again as one", async () => {
    const tool = new SimTool("git.comment", "reconcilable").then("timeout", "timeout");
    const told: unknown[][] = [];
    const execute = tool.execute.bind(tool) as ToolAdapter["execute"];
    tool.execute = ((...a: Parameters<ToolAdapter["execute"]>) => {
      told.push(a.slice(3));
      return execute(...a);
    }) as never;
    const submitted = [toolUse("s1", "submit_program", { base: baseOf(MODULE, 1, "mandate/0.8" as never), ops: ops(commenting("a", "fixed")) })];
    const w = await planned(checker, [submitted, finish()], { src: program().replace("mandate @ 0.4", "mandate @ 0.8"), tools: [tool], lock: { role_classes: { platform_lead: "restricted", release_manager: "restricted" } } });
    const stopped = await runPlan(w, "sub");
    expect(stopped.state, JSON.stringify([w.told, stopped.error, stopped.attention])).toBe("attention_required");
    const [action] = await w.rt.journal.actions("sub");
    await reconcile(w, w.alice, "sub", action!.operation_key);
    expect(told).toEqual([[FIRST], [AGAIN]]);
  });
});

/** Two components landed as one set: `left`, then `right`. */
const landing = (language: string, root: (c: string) => string): string => `mandate @ ${language}

module test.landing @ 0.1

use std.{component, git, human}

role owner "Owner"

type Change = { files: List<Text> }

contract Listed(change: Change) {
  accept listed "The change names its files" by static len(change.files) >= 1
  accept seen "The owner approves the change" by human.approve(role: "owner")
}

component left {
  repo  "acme/left"
  root  ${JSON.stringify(root("left"))}
  lang  ts
  owner role "owner"
}

component right {
  repo  "acme/right"
  root  ${JSON.stringify(root("right"))}
  lang  ts
  owner role "owner"
}

capability Repos = component.repo(left, right)

workflow Land() -> Text
  caps   Repos
  budget { time: 1h }
{
  let first = Change { files: ["a.ts"] }
  let a = verify first against Listed(first)
  let second = Change { files: ["a.ts"] }
  let b = verify second against Listed(second)
  let landed = changeset(a) {
    member left = git.merge(a)
    member right = git.merge(b)
    order left, right
    approve role "owner"
  } idempotent_by "k"
  "landed"
}
`;

/** The set, started and approved by its owner, each change and then each member and the set, over a GitHub that `through` stands before. */
async function lands(language: string, runId: string, prepare: (repos: Record<string, FakeGitHub>) => void, through: (inner: typeof fetch) => typeof fetch) {
  const root = (c: string): string => join(workdir, c).replace(/\\/g, "/");
  for (const c of ["left", "right"]) {
    mkdirSync(root(c), { recursive: true });
    writeFileSync(join(root(c), "a.ts"), `// ${c}\n`);
  }
  const gh = fakeGitHubs(["acme/left", "acme/right"]);
  prepare(gh.repos);
  const w = await world(landing(language, root), { lock: LOCK, decisions: { keys: new TrustedKeys([alice.publicKey]) } });
  w.adapters.tools["git.merge"] = new GitHubMerges({ token: "made-up", repos: Object.keys(gh.repos), fetch: through(gh.fetch) });
  w.adapters.workspace = { prepare: async (cs) => Object.fromEntries(cs.map((c) => [c.name, { base: gh.repos[c.repo]!.refs.get("heads/main")! }])) };
  let run = await w.rt.startRun({ pkg: w.pkg, workflow: "Land", input: {}, runId });
  for (let i = 0; run.state === "waiting"; i++) {
    run = await w.rt.decideAction(runId, { sender: "alice", messageId: `${runId}-${i}` }, { signed: signDecision(alice, await w.rt.shown(runId, "wait"), { kind: "approve", member: "alice", at: new Date(w.adapters.clock.now()) }) });
  }
  return { w, run, gh };
}

describe("a change set whose member is sent again after a lost response", () => {
  /** The first member merges and its answer is lost; the reconciliation and the merge sent again meet a pull request shown as it was. */
  async function again(language: string, runId: string) {
    let behind = false;
    const { w, run, gh } = await lands(language, runId, (repos) => void repos["acme/left"]!.mergeFaults.push("lose_response"), (f) => unmerged(f, () => behind));
    expect(run.state, JSON.stringify(run.error)).toBe("attention_required");
    const lost = (await w.rt.journal.actions(runId)).find((a) => a.state === "unknown_outcome")!;
    behind = true;
    const after = await reconcile(w, alice, runId, lost.operation_key);
    expect(gh.repos["acme/left"]!.pulls).toMatchObject([{ merged: true }]);
    expect(gh.repos["acme/right"]!.pulls).toHaveLength(0);
    const [set] = await w.db.query<{ state: string }>("select state from changesets where run_id = $1", [runId]);
    return { run: after, action: (await w.rt.journal.action(lost.operation_key))!, set: set!.state };
  }

  it("a run of 0.8: the 405 of a merge that already happened leaves the set partial, for a person", async () => {
    const { run, action, set } = await again("0.8", "set-08");
    expect(action).toMatchObject({ state: "unknown_outcome", detail: expect.stringContaining("HTTP 405") });
    expect({ run: run.state, set }).toEqual({ run: "attention_required", set: "partial" });
    expect(isObj(run.attention) && ((run.attention["changeset_partial"] as Obj)["stopped_at"] as Obj)).toMatchObject({ component: "left", state: "unknown_outcome" });
  });

  it("a run of 0.7 is as it was: the member is rejected and the set failed", async () => {
    const { run, action, set } = await again("0.7", "set-07");
    expect(action).toMatchObject({ state: "rejected", detail: "PUT acme/left/pulls/1/merge: HTTP 405 Pull Request is not mergeable" });
    expect({ run: run.state, set }).toEqual({ run: "failed", set: "failed" });
  });

  it("a run of 0.8: a 409 on a member's first request is rejected, and the set fails", async () => {
    const { w, run } = await lands("0.8", "set-first", (repos) => void repos["acme/left"]!.mergeFaults.push(409), (f) => f);
    expect(run.state).toBe("failed");
    const [first, second] = (await w.rt.journal.actions("set-first")).sort((a, b) => (a.state < b.state ? 1 : -1));
    expect(first).toMatchObject({ state: "rejected", detail: expect.stringContaining("HTTP 409") });
    expect(second).toMatchObject({ state: "prepared" });
  });
});
