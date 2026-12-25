import * as c from "../canonical/reference.mjs";
import { testKey } from "../canonical/cases.mjs";
import { loadSchema, matches } from "../canonical/schema.mjs";
import { LIBRARIES } from "../ir/reference.mjs";
import { readProgramText } from "../ir/text.mjs";
import * as l from "./reference.mjs";

const schema = loadSchema("lock.schema.json");
const SHAPE = new Set(["unknown_field", "missing_field", "wrong_shape", "unsupported_feature", "unavailable_isolation", "unknown_scheme", "unsupported_format", "digest", "decimal_form"]);
const agrees = (d, reason) => {
  const ok = matches(schema, d);
  if (!reason && !ok) return "the schema refuses a valid document";
  if (reason && SHAPE.has(reason) && ok) return `the schema accepts a document refused as ${reason}`;
  return null;
};
const copy = (v) => JSON.parse(JSON.stringify(v));
const change = (base, path, value) => {
  const d = copy(base);
  const o = path.slice(0, -1).reduce((x, k) => x[k], d);
  if (value === undefined) delete o[path.at(-1)];
  else o[path.at(-1)] = value;
  return d;
};
const no = (name, rules, input, refused) => ({ name, rules, ...input, refused });
const utf8 = (s) => Buffer.from(s, "utf8");
const distinct = () => {
  const seen = new Map();
  return (k, name) => {
    if (seen.has(k) && seen.get(k) !== name) return `the digest is that of ${seen.get(k)}`;
    seen.set(k, name);
    return null;
  };
};

const TEXT = `mandate @ 1.0
module office.copy @ 1.0
use std.table.{unique}
use adapters.csv.{read_csv, write_new_csv}
role clerk "Clerk"
input list: File "List"
output out: Folder "Out"
type Row = { no: Text "No" }
workflow Copy() -> Receipt
  owner clerk
  caps [fs.read(list), fs.write_new(out)]
  budget { time: 5m }
{
  let t = read_csv(list, as: Row)
  let u = unique(t.rows, by: r => r.no)
  ignore(t.rejected, "none expected")
  ignore(u.repeated, "seen before")
  write_new_csv(out, "copy.csv", u.kept)
}
`;
const program = readProgramText(TEXT);
const table = {
  format: "mandate/library/1.0", name: "std.table", version: "1.0.0", requires: {}, modules: {},
  intrinsics: Object.keys(LIBRARIES["std.table"]).sort(c.compareUtf16),
};
const manifest = {
  format: "mandate/adapter/1.0", name: "adapters.csv", version: "1.0.0", isolation: "defined", destinations: [], secrets: [],
  targets: Object.fromEntries(["linux-x86_64", "macos-aarch64", "windows-x86_64"].map((t) => [t, { bytes: 1000, digest: c.rawDigest(utf8(`made-up ${t}`)) }])),
  operations: {
    read_csv: {
      effect: "read_only", retry: "read_only", key: null, reconcile: null, touches: ["input"], time_ms: 60000, output_bytes: 16777216,
      input_schema: { type: "object", properties: { file: { type: "string" } } }, output_schema: { type: "object" },
    },
    write_new_csv: {
      effect: "write", retry: "non_retryable", key: null, reconcile: null, touches: ["output"], time_ms: 60000, output_bytes: 65536,
      input_schema: { type: "object", properties: { name: { type: "string" }, rows: { type: "array" } } }, output_schema: { type: "object" },
    },
  },
};
const portable = {
  format: "mandate/portable/1.0",
  libraries: { "std.table": { digest: c.digest(table), version: "1.0.0" } },
  adapters: { "adapters.csv": { manifest: c.digest(manifest), version: "1.0.0" } },
  assurance: { retest: "stop", sample_rows: 10, supervised_runs: 3 },
  isolation: "defined",
  lineage: null,
  signatures: [],
};
const base = l.packageDocument(program, portable);
const K = c.digest(base);
const older = c.rawDigest(utf8("made-up older version"));
const one = testKey("made-up preparer");
const two = testKey("made-up second preparer");
const signed = (d, ...keys) => {
  const out = copy(d);
  const k = c.digest(l.packageDocument(program, out));
  out.signatures = keys
    .map((key) => {
      const s = { at: "2026-12-25T10:00:00.000Z", public_key: key.publicKey, scheme: "ed25519" };
      return { ...s, signature: key.sign(l.statement(k, out, s)) };
    })
    .sort((a, b) => c.compareUtf16(l.keyId(a), l.keyId(b)));
  return out;
};
const file = (d, text = TEXT) => ({ text: `${text}--- mandate portable 1.0\n${c.write(d)}\n` });
const sameK = { expect: { package_digest: K } };
const withOne = signed(portable, one);
const both = signed({ ...portable, lineage: older }, one, two);
const middle = { ...table, name: "std.more", intrinsics: [], requires: { "std.table": c.digest(table) } };

const files = {
  file: "lock/files.json",
  about: "`.mdt` files with their portable part. The reader has loaded the library std.table of libraries.json. `padding` is a number of spaces after `text`.",
  run: (x) => l.openText(utf8(x.text + " ".repeat(x.padding ?? 0)), [table]),
  also: (x, reason) => (reason ? null : agrees(JSON.parse(l.split(utf8(x.text)).portable), null)),
  cases: [
    { name: "a file without signatures", rules: ["LOCK-1", "LOCK-2", "LOCK-11", "LOCK-13", "LOCK-20"], ...file(portable), ...sameK },
    { name: "no line end at the end", rules: ["LOCK-2"], text: file(portable).text.slice(0, -1), ...sameK },
    { name: "CRLF line ends", rules: ["LOCK-2"], text: file(portable).text.replaceAll("\n", "\r\n"), ...sameK },
    { name: "a comment in the program", rules: ["LOCK-22"], ...file(withOne, `// made up\n${TEXT}`), ...sameK },
    { name: "one signature", rules: ["LOCK-20", "LOCK-70", "LOCK-73"], ...file(withOne), ...sameK },
    { name: "two signatures and an earlier version", rules: ["LOCK-20", "LOCK-22", "LOCK-72", "LOCK-73"], ...file(both), ...sameK },
    no("no portable part", ["LOCK-4"], { text: TEXT }, "not_locked"),
    no("a later portable part", ["LOCK-3"], { text: file(portable).text.replace("portable 1.0", "portable 2.0") }, "unsupported_trailer"),
    no("a space after the line", ["LOCK-3"], { text: file(portable).text.replace("portable 1.0", "portable 1.0 ") }, "unsupported_trailer"),
    no("the line without an object", ["LOCK-2"], { text: `${TEXT}--- mandate portable 1.0\n` }, "trailer"),
    no("text after the object", ["LOCK-2"], { text: `${file(portable).text}// more\n` }, "trailer"),
    no("two portable parts", ["LOCK-2"], { text: file(portable).text + file(portable, "").text }, "trailer"),
    no("two line ends at the end", ["LOCK-2"], { text: `${file(portable).text}\n` }, "trailer"),
    no("an object that is not canonical", ["LOCK-2"], { text: file(portable).text.replace('{"adapters"', '{ "adapters"') }, "not_canonical"),
    no("a file with no program", ["LOCK-1"], file(portable, ""), "unsupported_language"),
    no("an unknown member", ["LOCK-10"], file(change(portable, ["note"], "x")), "unknown_field"),
    no("a tariff in the file", ["LOCK-10"], file(change(portable, ["tariff"], {})), "unknown_field"),
    no("a member missing", ["LOCK-10"], file(change(portable, ["lineage"], undefined)), "missing_field"),
    no("a portable part that is too deep", ["LOCK-6"], file(change(portable, ["lineage"], JSON.parse("[".repeat(60) + "]".repeat(60)))), "depth"),
    no("a setting missing", ["LOCK-13"], file(change(portable, ["assurance", "retest"], undefined)), "missing_field"),
    ...[
      ["libraries that are a list", ["libraries"], [], "wrong_shape"],
      ["an adapter among the libraries", ["libraries", "adapters.text"], { digest: older, version: "1.0.0" }, "wrong_shape"],
      ["a library among the adapters", ["adapters", "std.more"], { manifest: older, version: "1.0.0" }, "wrong_shape"],
      ["a pin whose name is no path", ["libraries", "table"], { digest: older, version: "1.0.0" }, "wrong_shape"],
      ["a pin with another member", ["libraries", "std.table", "path"], "made-up", "unknown_field"],
      ["a pin without a digest", ["adapters", "adapters.csv", "manifest"], "made-up", "digest"],
      ["a pin without a version of numbers", ["libraries", "std.table", "version"], "latest", "wrong_shape"],
      ["an unknown isolation", ["isolation"], "none", "wrong_shape"],
      ["an earlier version that is no digest", ["lineage"], "made-up", "digest"],
      ["signatures that are no list", ["signatures"], {}, "wrong_shape"],
      ["an unknown value of retest", ["assurance", "retest"], "never", "wrong_shape"],
      ["1001 rows to show", ["assurance", "sample_rows"], 1001, "wrong_shape"],
      ["fewer than no supervised runs", ["assurance", "supervised_runs"], -1, "wrong_shape"],
      ["a later format of the portable part", ["format"], "mandate/portable/2.0", "unsupported_format"],
    ].map(([n, path, value, refused]) => no(n, ["LOCK-10"], file(change(portable, path, value)), refused)),
    no("a portable part that is a list", ["LOCK-10"], { text: `${TEXT}--- mandate portable 1.0\n[]\n` }, "wrong_shape"),
    no("a signature with another member", ["LOCK-10"], file(change(withOne, ["signatures", 0, "name"], "made-up")), "unknown_field"),
    no("a signature without a time", ["LOCK-10"], file(change(withOne, ["signatures", 0, "at"], "today")), "time"),
    no("a portable part over 1 MiB", ["LOCK-5"], { text: file(portable).text.slice(0, -1), padding: 1048576 }, "size"),
    no("a file over the limits of both parts", ["LOCK-5"], { text: "", padding: 2097217 }, "size"),
    no("the kept setting shadow", ["LOCK-10"], file(change(portable, ["assurance", "shadow"], true)), "unsupported_feature"),
    no("the kept setting question_rate", ["LOCK-10"], file(change(portable, ["assurance", "question_rate"], 1)), "unsupported_feature"),
    no("the kept value ask of retest", ["LOCK-10"], file(change(portable, ["assurance", "retest"], "ask")), "unsupported_feature"),
    no("isolation that 1.0 cannot give", ["LOCK-12"], file(change(portable, ["isolation"], "isolated")), "unavailable_isolation"),
    no("a library without its pin", ["LOCK-11"], file(change(portable, ["libraries"], {})), "pin_missing"),
    no("an adapter without its pin", ["LOCK-11"], file(change(portable, ["adapters"], {})), "pin_missing"),
    no("a pin that nothing uses", ["LOCK-11"], file(change(portable, ["adapters", "adapters.excel"], portable.adapters["adapters.csv"])), "pin_unused"),
    no("a loaded library that is not the pinned one", ["LOCK-30"], file(change(portable, ["libraries", "std.table", "digest"], older)), "library_mismatch"),
    no("a signature of another scheme", ["LOCK-71"], file(change(withOne, ["signatures", 0, "scheme"], "rsa")), "unknown_scheme"),
    no("the kept scheme webauthn", ["LOCK-71"], file(change(withOne, ["signatures", 0, "scheme"], "webauthn")), "unsupported_feature"),
    no("one key twice", ["LOCK-72"], file({ ...withOne, signatures: [withOne.signatures[0], withOne.signatures[0]] }), "duplicate_item"),
    no("signatures out of order", ["LOCK-72"], file({ ...both, signatures: [...both.signatures].reverse() }), "not_sorted"),
    no("the program changed after signing", ["LOCK-70"], file(withOne, TEXT.replace("copy.csv", "c0py.csv")), "signature_invalid"),
    no("an adapter changed after signing", ["LOCK-70"], file(change(withOne, ["adapters", "adapters.csv", "manifest"], older)), "signature_invalid"),
    no("a protection loosened after signing", ["LOCK-70"], file(change(withOne, ["assurance", "sample_rows"], 9)), "signature_invalid"),
    no("the earlier version changed after signing", ["LOCK-70"], file(change(withOne, ["lineage"], older)), "signature_invalid"),
    no("the time changed after signing", ["LOCK-70"], file(change(withOne, ["signatures", 0, "at"], "2026-12-25T10:00:00.001Z")), "signature_invalid"),
    no("the key changed after signing", ["LOCK-70"], file(change(withOne, ["signatures", 0, "public_key"], two.publicKey)), "signature_invalid"),
  ],
};

const ownK = distinct();
const other = (name, path, value) => ({ name, rules: ["LOCK-21"], document: change(base, path, value) });
const packages = {
  file: "lock/packages.json",
  about: "Package documents. Each differs from the first in one member, and every digest is another one.",
  run: (x) => ({ package_digest: c.digest(x.document) }),
  also: (x) => agrees(x.document, null) ?? ownK(c.digest(x.document), x.name),
  cases: [
    { name: "the package of files.json", rules: ["LOCK-20"], document: base, ...sameK },
    other("another program", ["program"], older),
    other("another library", ["libraries", "std.table", "digest"], older),
    other("another version of a library", ["libraries", "std.table", "version"], "1.0.1"),
    other("another adapter", ["adapters", "adapters.csv", "manifest"], older),
    other("another version of an adapter", ["adapters", "adapters.csv", "version"], "1.0.1"),
    other("fewer supervised runs", ["assurance", "supervised_runs"], 2),
    other("fewer rows shown", ["assurance", "sample_rows"], 9),
    other("tests run again without asking", ["assurance", "retest"], "auto"),
  ],
};

const source = (d) => ({ document: { format: "mandate/source/1.0", portable: d, program } });
const sources = {
  file: "lock/sources.json",
  about: "The same two parts as one JSON document.",
  run: (x) => l.openSource(utf8(c.write(x.document)), [table]),
  also: (x, reason) => agrees(x.document, reason),
  cases: [
    { name: "without signatures", rules: ["LOCK-5"], ...source(portable), ...sameK },
    { name: "with signatures", rules: ["LOCK-5"], ...source(both), ...sameK },
    no("without the portable part", ["LOCK-5"], { document: { format: "mandate/source/1.0", program } }, "missing_field"),
    no("a source that is a list", ["LOCK-5"], { document: [] }, "wrong_shape"),
    no("a source with another member", ["LOCK-5"], { document: { ...source(portable).document, path: "made-up" } }, "unknown_field"),
    no("a later format", ["LOCK-5"], { document: { ...source(portable).document, format: "mandate/source/2.0" } }, "unsupported_format"),
  ],
};

const libraries = {
  file: "lock/libraries.json",
  about: "Library documents and their digests.",
  run: (x) => ({ digest: l.libraryDigest(x.library) }),
  also: (x, reason) => agrees(x.library, reason),
  cases: [
    { name: "std.table", rules: ["LOCK-30", "LOCK-31"], library: table },
    { name: "a library that requires another", rules: ["LOCK-30"], library: middle },
    no("std.table without one of its functions", ["LOCK-31"], { library: { ...table, intrinsics: table.intrinsics.slice(1) } }, "intrinsics"),
    no("another library with functions of the language", ["LOCK-31"], { library: { ...middle, intrinsics: ["sum"] } }, "intrinsics"),
    ...[
      ["a library that is a list", []],
      ["a library whose name is no path", { ...middle, name: "more" }],
      ["a library without a version of numbers", { ...middle, version: "latest" }],
      ["modules that are a list", { ...middle, modules: [] }],
      ["a requirement whose name is no path", { ...middle, requires: { table: older } }],
      ["functions that are no list", { ...middle, intrinsics: {} }],
      ["a later format of a library", { ...middle, format: "mandate/library/2.0" }, "unsupported_format"],
      ["a library without its format", change(middle, ["format"], undefined), "missing_field"],
      ["a library with another member", { ...middle, path: "made-up" }, "unknown_field"],
    ].map(([n, library, refused = "wrong_shape"]) => no(n, ["LOCK-30"], { library }, refused)),
    no("a requirement without a digest", ["LOCK-30"], { library: { ...middle, requires: { "std.table": "1.0.0" } } }, "digest"),
  ],
};
const pins = (...libs) => Object.fromEntries(libs.map((x) => [x.name, { digest: c.digest(x), version: x.version }]));
const strange = { ...middle, requires: { "std.table": older } };
const closure = {
  file: "lock/closure.json",
  about: "What a program uses, the library pins of its file, and the library documents the reader has loaded.",
  run: (x) => {
    l.checkPins({ uses: x.uses.map((from) => ({ from })) }, { libraries: x.pins, adapters: {} }, x.loaded);
    return {};
  },
  cases: [
    { name: "a required library is pinned too", rules: ["LOCK-11", "LOCK-32"], uses: ["std.more"], pins: pins(middle, table), loaded: [middle, table] },
    no("a required library without its pin", ["LOCK-32"], { uses: ["std.more"], pins: pins(middle), loaded: [middle, table] }, "pin_missing"),
    no("a required library pinned under another version", ["LOCK-30"], { uses: ["std.table"], pins: { "std.table": { digest: c.digest(table), version: "1.0.1" } }, loaded: [table] }, "library_mismatch"),
    no("a library that the reader has not loaded", ["LOCK-30"], { uses: ["std.more"], pins: pins(middle, table), loaded: [table] }, "library_mismatch"),
    no("a requirement that names another digest than the pin", ["LOCK-32"], { uses: ["std.more"], pins: pins(strange, table), loaded: [strange, table] }, "library_mismatch"),
    no("a required library pinned with another digest", ["LOCK-32"], { uses: ["std.more"], pins: { ...pins(middle), "std.table": { digest: older, version: "1.0.0" } }, loaded: [middle, table] }, "library_mismatch"),
  ],
};

const OP = (path, value) => ({ manifest: change(manifest, ["operations", ...path], value) });
const keyed = change(manifest, ["operations", "write_new_csv"], { ...manifest.operations.write_new_csv, retry: "reconcilable", key: "name", reconcile: "read_csv" });
const party = { company: "Made-up Inc.", country: "US", host: "api.example.com" };
const adapters = {
  file: "lock/adapters.json",
  about: "Adapter manifests and the digests a package pins.",
  run: (x) => {
    l.checkAdapter(x.manifest);
    return { digest: c.digest(x.manifest) };
  },
  also: (x, reason) => agrees(x.manifest, reason),
  cases: [
    { name: "a manifest", rules: ["LOCK-40", "LOCK-41"], manifest },
    { name: "an operation with a key and a way to reconcile", rules: ["LOCK-44"], manifest: keyed },
    { name: "an outside party and a secret", rules: ["LOCK-40"], manifest: { ...manifest, destinations: [{ company: "Made-up Inc.", country: "US", host: "api.example.com" }], secrets: ["API_KEY"] } },
    no("no list of destinations", ["LOCK-40"], { manifest: change(manifest, ["destinations"], undefined) }, "missing_field"),
    no("no limit of time", ["LOCK-40"], OP(["read_csv", "time_ms"], undefined), "missing_field"),
    ...[
      ["a later format of a manifest", ["format"], "mandate/adapter/2.0", "unsupported_format"],
      ["an adapter outside adapters", ["name"], "std.csv"],
      ["an adapter whose name is no path", ["name"], "adapters.CSV"],
      ["an adapter without a version of numbers", ["version"], "latest"],
      ["an unknown isolation", ["isolation"], "none"],
      ["destinations that are no list", ["destinations"], {}],
      ["a destination with another member", ["destinations"], [{ ...party, path: "made-up" }], "unknown_field"],
      ["a destination without a company", ["destinations"], [{ ...party, company: "" }]],
      ["a destination whose country is no code", ["destinations"], [{ ...party, country: "usa" }]],
      ["a destination whose host is an address", ["destinations"], [{ ...party, host: "https://api.example.com" }]],
      ["a destination twice", ["destinations"], [party, party], "duplicate_item"],
      ["destinations out of order", ["destinations"], [{ ...party, company: "Other Inc." }, party], "not_sorted"],
      ["secrets that are no list", ["secrets"], {}],
      ["a secret whose name is no variable", ["secrets"], ["api key"]],
      ["a secret twice", ["secrets"], ["API_KEY", "API_KEY"], "duplicate_item"],
      ["operations that are a list", ["operations"], []],
      ["no operation", ["operations"], {}],
      ["an operation whose name is no name", ["operations", "Read"], manifest.operations.read_csv],
      ["an input schema that is a list", ["operations", "read_csv", "input_schema"], []],
      ["an output schema that is a text", ["operations", "read_csv", "output_schema"], "made-up"],
      ["an output of no bytes", ["operations", "read_csv", "output_bytes"], 0],
      ["an operation of no time", ["operations", "read_csv", "time_ms"], 0],
    ].map(([n, path, value, refused = "wrong_shape"]) => no(n, ["LOCK-40"], { manifest: change(manifest, path, value) }, refused)),
    ...[
      ["a target with another member", { bytes: 1, digest: older, path: "made-up" }, "unknown_field"],
      ["a target without a digest", { bytes: 1, digest: "made-up" }, "digest"],
    ].map(([n, value, refused]) => no(n, ["LOCK-41"], { manifest: change(manifest, ["targets", "linux-x86_64"], value) }, refused)),
    ...[
      ["an unknown effect", "effect", "delete"], ["an unknown retry", "retry", "always"], ["a key that is no name", "key", "The name"],
      ["a way to reconcile that is no name", "reconcile", "Read it"],
    ].map(([n, member, value]) => no(n, ["LOCK-44"], { manifest: change(keyed, ["operations", "write_new_csv", member], value) }, "wrong_shape")),
    no("a way to reconcile that does not exist", ["LOCK-44"], { manifest: change(keyed, ["operations", "write_new_csv", "reconcile"], "read_xml") }, "operation"),
    no("a way to reconcile that nothing uses", ["LOCK-44"], OP(["write_new_csv", "reconcile"], "read_csv"), "operation"),
    ...[
      ["touches that are no list", {}, "wrong_shape"], ["an unknown kind of place", ["screen"], "wrong_shape"], ["a kind of place twice", ["output", "output"], "duplicate_item"],
      ["kinds of place out of order", ["output", "input"], "not_sorted"],
    ].map(([n, value, refused]) => no(n, ["LOCK-45"], OP(["write_new_csv", "touches"], value), refused)),
    { name: "every word that a schema may use", rules: ["LOCK-46"], manifest: change(manifest, ["operations", "read_csv", "output_schema"], {
      type: "object", title: "Rows", description: "made-up", additionalProperties: false, required: ["rows"],
      properties: { type: { const: null }, rows: { type: "array", minItems: 0, maxItems: 9, items: { type: "object", additionalProperties: true, properties: { no: { type: "string", minLength: 1, maxLength: 9 }, n: { type: "integer", minimum: -1, maximum: 9 }, paid: { type: "boolean" }, none: { type: "null" }, kind: { enum: ["a", 1, null] } } } } },
    }) },
    ...[
      ["a number with a fraction in a schema", { type: "number" }],
      ["an unknown word in a schema", { type: "string", pattern: "^a$" }],
      ["an unknown word deep in a schema", { type: "array", items: { type: "object", properties: { a: { format: "date" } } } }],
      ["a word that only notes something for others", { $schema: "made-up", type: "object" }],
      ["a schema with several types", { type: ["string", "null"] }],
      ["a schema with alternatives", { anyOf: [{ type: "string" }] }],
      ["a schema that is a truth value", { type: "array", items: true }],
      ["other members under a schema", { type: "object", additionalProperties: { type: "string" } }],
      ["a length below zero", { type: "string", minLength: -1 }],
      ["a required name that is no text", { type: "object", required: [1] }],
      ["a choice of nothing", { enum: [] }],
      ["a choice and one value together", { enum: ["a"], const: "a" }],
    ].map(([n, value]) => no(n, ["LOCK-46"], OP(["read_csv", "output_schema"], value), "adapter_schema")),
    no("a loose schema of the input", ["LOCK-46"], { manifest: change(keyed, ["operations", "write_new_csv", "input_schema", "examples"], []) }, "adapter_schema"),
    no("an adapter that needs isolation", ["LOCK-12"], { manifest: { ...manifest, isolation: "isolated" } }, "unavailable_isolation"),
    no("no target", ["LOCK-41"], { manifest: { ...manifest, targets: {} } }, "wrong_shape"),
    no("an unknown target", ["LOCK-41"], { manifest: { ...manifest, targets: { "other-x86_64": manifest.targets["linux-x86_64"] } } }, "wrong_shape"),
    no("a size of zero", ["LOCK-41"], { manifest: change(manifest, ["targets", "linux-x86_64", "bytes"], 0) }, "wrong_shape"),
    no("a write that says it only reads", ["LOCK-44"], OP(["write_new_csv", "retry"], "read_only"), "operation"),
    no("idempotent without a key", ["LOCK-44"], OP(["write_new_csv", "retry"], "idempotent"), "operation"),
    no("a key that is no input", ["LOCK-44"], { manifest: change(keyed, ["operations", "write_new_csv", "key"], "number") }, "operation"),
    no("reconciled by a write", ["LOCK-44"], { manifest: change(keyed, ["operations", "write_new_csv", "reconcile"], "write_new_csv") }, "operation"),
    no("a read that touches an output", ["LOCK-45"], OP(["read_csv", "touches"], ["output"]), "operation"),
  ],
};

const holder = c.rawDigest(c.fromBase64url(one.publicKey));
const binding = { format: "mandate/binding/1.0", package: K, model: null, roles: { clerk: [holder] }, secrets: {} };
const near = {
  provider: "openai_compatible", endpoint: "http://localhost:11434/v1", model: "made-up-model", effort: null, max_output_tokens: 4096, revision: null, secret: null, destination: null,
};
const far = { ...near, endpoint: "https://api.example.com/v1", secret: "made-up", destination: { company: "Made-up Inc.", country: "US" } };
const need = (over = {}) => ({ features: [], roles: ["clerk"], package: K, adapter_secrets: {}, ...over });
const infer = need({ features: ["infer"] });
const steps = (...names) => need({ features: ["infer"], steps: names });
const byStep = (models_by_step, model = near) => ({ ...binding, model, models_by_step });
const secret = need({ adapter_secrets: { "adapters.csv": ["API_KEY"] } });
const ownB = distinct();
const bindings = {
  file: "lock/bindings.json",
  about: "Local bindings, against what the package needs. Every valid one has its own digest.",
  run: (x) => {
    const p = { features: x.needs.features, defs: Object.fromEntries(x.needs.roles.map((n) => [n, { kind: "role" }])) };
    if (x.needs.steps) p.defs.Run = { kind: "workflow", body: { result: {}, steps: x.needs.steps.map((name) => ({ do: "let", name, value: { op: "call", fn: "infer_each", args: [] } })) } };
    const from = Object.entries(x.needs.adapter_secrets).map(([name, secrets]) => ({ name, secrets }));
    return { digest: l.bind(p, x.needs.package, from, x.binding) };
  },
  also: (x, reason) => agrees(x.binding, reason) ?? (reason ? null : ownB(c.digest(x.binding), x.name)),
  cases: [
    { name: "no model", rules: ["LOCK-50", "LOCK-52"], needs: need(), binding },
    { name: "another holder of the role", rules: ["LOCK-50"], needs: need(), binding: { ...binding, roles: { clerk: [older] } } },
    { name: "a model on this computer", rules: ["LOCK-50", "LOCK-51"], needs: infer, binding: { ...binding, model: near } },
    { name: "another model", rules: ["LOCK-50", "LOCK-51"], needs: infer, binding: { ...binding, model: { ...near, model: "made-up-model-2" } } },
    { name: "other weights under the same name", rules: ["LOCK-50", "LOCK-51"], needs: infer, binding: { ...binding, model: { ...near, revision: "made-up-model-2026-12-01" } } },
    { name: "a role with a capital inside", rules: ["LOCK-52"], needs: need({ roles: ["mainBoss"] }), binding: { ...binding, roles: { mainBoss: [holder] } } },
    { name: "a model elsewhere", rules: ["LOCK-51"], needs: infer, binding: { ...binding, model: far } },
    { name: "the secret of an adapter", rules: ["LOCK-53"], needs: secret, binding: { ...binding, secrets: { "adapters.csv": { API_KEY: "made-up" } } } },
    no("a binding for another package", ["LOCK-55"], { needs: need(), binding: { ...binding, package: older } }, "binding_package"),
    no("a model missing", ["LOCK-51"], { needs: infer, binding }, "binding"),
    no("a model that does not say its revision", ["LOCK-51"], { needs: infer, binding: change({ ...binding, model: near }, ["model", "revision"], undefined) }, "missing_field"),
    no("a model that nothing needs", ["LOCK-51"], { needs: need(), binding: { ...binding, model: near } }, "binding"),
    ...[
      ["a revision that is empty", ["revision"], ""], ["a provider that is no name", ["provider"], "Made Up"], ["a model without a name", ["model"], ""],
      ["an effort that is empty", ["effort"], ""], ["a secret without a name", ["secret"], ""], ["an answer of no tokens", ["max_output_tokens"], 0],
      ["an address that is a number", ["endpoint"], 1], ["an address that is none", ["endpoint"], "made-up", "binding"], ["a fragment in the address", ["endpoint"], "https://api.example.com/v1#a", "binding"],
      ["a password in the address", ["endpoint"], "https://:made-up@api.example.com/v1", "binding"], ["another protocol", ["endpoint"], "ftp://api.example.com/v1", "binding"],
      ["a query in the address", ["endpoint"], "https://api.example.com/v1?a=1", "binding"],
      ["a destination with another member", ["destination", "host"], "api.example.com", "unknown_field"], ["a destination without a company", ["destination", "company"], ""],
      ["a destination whose country is no code", ["destination", "country"], "usa"], ["a model with another member", ["path"], "made-up", "unknown_field"],
    ].map(([n, path, value, refused = "wrong_shape"]) => no(n, ["LOCK-51"], { needs: infer, binding: change({ ...binding, model: far }, ["model", ...path], value) }, refused)),
    ...[
      ["LOCK-10", "a later format of a binding", ["format"], "mandate/binding/2.0", "unsupported_format"],
      ["LOCK-55", "a package that is no digest", ["package"], "made-up", "digest"],
      ["LOCK-52", "roles that are a list", ["roles"], []],
      ["LOCK-52", "a role that is no name", ["roles", "The boss"], [holder]],
      ["LOCK-52", "a role with an empty list of holders", ["roles", "clerk"], [], "binding"],
      ["LOCK-52", "a holder that is no key id", ["roles", "clerk"], ["made-up"], "digest"],
      ["LOCK-52", "a holder twice", ["roles", "clerk"], [holder, holder], "binding"],
      ["LOCK-52", "holders out of order", ["roles", "clerk"], [older, holder].sort(c.compareUtf16).reverse(), "binding"],
      ["LOCK-53", "secrets that are a list", ["secrets"], []],
      ["LOCK-53", "secrets of something that is no path", ["secrets", "csv"], { API_KEY: "made-up" }],
      ["LOCK-53", "an adapter with no secret", ["secrets", "adapters.csv"], {}],
      ["LOCK-53", "a secret whose name is no variable", ["secrets", "adapters.csv"], { "api key": "made-up" }],
      ["LOCK-53", "a secret kept under no name", ["secrets", "adapters.csv"], { API_KEY: "" }],
    ].map(([rule, n, path, value, refused = "wrong_shape"]) => no(n, [rule], { needs: need(), binding: change(binding, path, value) }, refused)),
    no("http to another computer", ["LOCK-51"], { needs: infer, binding: { ...binding, model: { ...far, endpoint: "http://api.example.com/v1" } } }, "binding"),
    no("a user name in the address", ["LOCK-51"], { needs: infer, binding: { ...binding, model: { ...far, endpoint: "https://someone@api.example.com/v1" } } }, "binding"),
    no("a model elsewhere that does not say where", ["LOCK-51"], { needs: infer, binding: { ...binding, model: { ...far, destination: null } } }, "binding"),
    no("a role without a holder", ["LOCK-52"], { needs: need(), binding: { ...binding, roles: {} } }, "binding"),
    no("a role the program does not have", ["LOCK-52"], { needs: need(), binding: { ...binding, roles: { clerk: [holder], chief: [holder] } } }, "binding"),
    no("a secret missing", ["LOCK-53"], { needs: secret, binding }, "binding"),
    { name: "another model for one step", rules: ["LOCK-50", "LOCK-57"], needs: steps("read", "review"), binding: byStep({ review: far }) },
    { name: "another model for the other step", rules: ["LOCK-50", "LOCK-57"], needs: steps("read", "review"), binding: byStep({ read: far }) },
    { name: "other models for two steps of three", rules: ["LOCK-57"], needs: steps("read", "review", "sort"), binding: byStep({ read: far, sort: { ...near, model: "made-up-model-2" } }) },
    { name: "a step beside two of one name", rules: ["LOCK-57"], needs: steps("read", "review", "review"), binding: byStep({ read: { ...far, model: "made-up-model-3" } }) },
    no("no step in models_by_step", ["LOCK-57"], { needs: steps("read", "review"), binding: byStep({}) }, "binding"),
    no("models_by_step as null", ["LOCK-57"], { needs: steps("read", "review"), binding: byStep(null) }, "wrong_shape"),
    no("models_by_step as a list", ["LOCK-57"], { needs: steps("read", "review"), binding: byStep([far]) }, "wrong_shape"),
    no("a step that is no name", ["LOCK-57"], { needs: steps("read", "review"), binding: byStep({ "The review": far }) }, "wrong_shape"),
    no("a step without a model", ["LOCK-57"], { needs: steps("read", "review"), binding: byStep({ review: null }) }, "wrong_shape"),
    no("a step whose model has another member", ["LOCK-57"], { needs: steps("read", "review"), binding: byStep({ review: { ...far, max_class: "public" } }) }, "unknown_field"),
    no("a step whose model is elsewhere and does not say where", ["LOCK-57"], { needs: steps("read", "review"), binding: byStep({ review: { ...far, destination: null } }) }, "binding"),
    no("a step that the program does not have", ["LOCK-57"], { needs: steps("read", "review"), binding: byStep({ look: far }) }, "binding"),
    no("a step whose name two steps have", ["LOCK-57"], { needs: steps("read", "review", "review"), binding: byStep({ review: far }) }, "binding"),
    no("no step left for the model of the binding", ["LOCK-57"], { needs: steps("read", "review"), binding: byStep({ read: far, review: far }) }, "binding"),
    no("a model for a step and none for the rest", ["LOCK-51", "LOCK-57"], { needs: steps("read", "review"), binding: byStep({ review: far }, null) }, "binding"),
    no("a model for a step of a program that calls none", ["LOCK-57"], { needs: need(), binding: byStep({ review: far }, null) }, "binding"),
    no("a path in a binding", ["LOCK-10"], { needs: need(), binding: { ...binding, inputs: { list: "made-up" } } }, "unknown_field"),
  ],
};

const band = (from, to, x = {}) => ({ from, to, input: "0.27", output: "1.1", cache_read: "0.07", cache_write: "0.27", ...x });
const tariff = {
  format: "mandate/tariff/1.0", provider: "made_up", model: "made-up-model", currency: "USD",
  source: { kind: "table", ref: "made-up price list" }, as_of: "2026-12-25T00:00:00.000Z",
  bands: [band(0, 990, { input: "0.54", output: "2.2" }), band(990, 1440)],
};
const banded = (...bands) => ({ tariff: { ...tariff, bands } });
const tariffs = {
  file: "lock/tariffs.json",
  about: "Tariffs, their digests, and what a call reserves and costs in millionths of the currency.",
  run: (x) => {
    const micros = l.reserve(x.tariff, x.tokens_in ?? 0, x.tokens_out ?? 0);
    const cost = x.by_kind && { cost_micros: l.cost(x.tariff, x.minute, x.by_kind) };
    return { digest: c.digest(x.tariff), ...(x.by_kind ? cost : { reserved_micros: micros }) };
  },
  also: (x, reason) => agrees(x.tariff, reason),
  cases: [
    { name: "two bands, the highest price counts", rules: ["LOCK-60", "LOCK-62"], tariff, tokens_in: 1000, tokens_out: 100, expect: { reserved_micros: 760 } },
    { name: "rounded up once, after the sum", rules: ["LOCK-62"], ...banded(band(0, 1440, { input: "0.3", cache_write: "0.3", output: "0.3" })), tokens_in: 1, tokens_out: 1, expect: { reserved_micros: 1 } },
    { name: "a sum that a double would round up", rules: ["LOCK-62"], ...banded(band(0, 1440, { input: "0.8", cache_write: "0.8", output: "0.6" })), tokens_in: 3, tokens_out: 1, expect: { reserved_micros: 3 } },
    { name: "writing to the cache costs more than input", rules: ["LOCK-62"], ...banded(band(0, 1440, { input: "3", cache_write: "3.75", output: "15" })), tokens_in: 1000, tokens_out: 1000, expect: { reserved_micros: 18750 } },
    ...[
      ["the cost of every kind of token in the first band", 0, [1000, 100, 200, 30], 667],
      ["the last minute of the first band", 989, [1000, 0, 0, 0], 540],
      ["the first minute of the second band", 990, [1000, 0, 0, 0], 270],
      ["the last minute of the day", 1439, [0, 1000, 0, 0], 70],
      ["a cost that is rounded up once, after the sum", 1000, [1, 1, 1, 0], 1],
      ["a cost of nothing", 5, [0, 0, 0, 0], 0],
    ].map(([name, minute, [input, cache_read, cache_write, output], cost_micros]) => ({ name, rules: ["LOCK-62"], tariff, minute, by_kind: { cache_read, cache_write, input, output }, expect: { cost_micros } })),
    { name: "nothing used", rules: ["LOCK-62"], tariff, tokens_in: 0, tokens_out: 0, expect: { reserved_micros: 0 } },
    ...[
      ["a later format of a tariff", ["format"], "mandate/tariff/2.0", "unsupported_format"],
      ["a tariff with another member", ["note"], "made-up", "unknown_field"],
      ["a tariff without a time", ["as_of"], "today", "time"],
      ["a tariff in a currency that does not exist", ["currency"], "ABC", "currency"],
      ["a tariff without a model", ["model"], ""],
      ["a tariff whose provider is no name", ["provider"], "Made Up"],
      ["a source with another member", ["source", "path"], "made-up", "unknown_field"],
      ["an unknown kind of source", ["source", "kind"], "memory"],
      ["a source that says nothing", ["source", "ref"], ""],
      ["no band", ["bands"], []],
      ["a band with another member", ["bands", 1, "note"], "made-up", "unknown_field"],
      ["a band that starts before the day", ["bands", 0, "from"], -1],
      ["a band that ends after the day", ["bands", 1, "to"], 1441],
    ].map(([n, path, value, refused = "wrong_shape"]) => no(n, ["LOCK-60"], { tariff: change(tariff, path, value) }, refused)),
    no("a gap between bands", ["LOCK-60"], banded(band(0, 600), band(601, 1440)), "tariff"),
    no("bands that overlap", ["LOCK-60"], banded(band(0, 600), band(599, 1440)), "tariff"),
    no("a band of no time", ["LOCK-60"], banded(band(0, 0), band(0, 1440)), "tariff"),
    no("a day that ends early", ["LOCK-60"], banded(band(0, 1439)), "tariff"),
    no("a negative price", ["LOCK-60"], banded(band(0, 1440, { input: "-1" })), "tariff"),
    no("a price with a zero at the end", ["LOCK-60"], banded(band(0, 1440, { input: "3.00" })), "decimal_form"),
    no("a price without its source", ["LOCK-60"], { tariff: change(tariff, ["source"], undefined) }, "missing_field"),
  ],
};

const settings = {
  file: "lock/settings.json",
  about: "The settings of the package, the user and the computer, and the ones in force.",
  run: (x) => ({ in_force: c.write(l.strictest(...x.settings)) }),
  cases: [
    { name: "the strictest of each", rules: ["LOCK-14"], settings: [portable.assurance, { retest: "auto", sample_rows: 50, supervised_runs: 0 }, { retest: "auto", sample_rows: 0, supervised_runs: 5 }], expect: { in_force: '{"retest":"stop","sample_rows":50,"supervised_runs":5}' } },
    { name: "looser settings change nothing", rules: ["LOCK-14"], settings: [portable.assurance, { retest: "auto", sample_rows: 0, supervised_runs: 0 }], expect: { in_force: '{"retest":"stop","sample_rows":10,"supervised_runs":3}' } },
  ],
};

const INFER = `mandate @ 1.0
module office.steps @ 1.0
use std.table.{infer_each}
use adapters.text.{read_text_folder}
role owner "Owner"
input notes: Folder "Notes"
type Got = { n: Int }
workflow Run(more: Bool) -> Int
  owner owner
  caps [fs.read(notes), model.infer(max_class: confidential)]
  budget { time: 5m, tokens: 1k, spend: 1.00 USD }
{
  let d = read_text_folder(notes)
  ignore(d.rejected, "none expected")
BODY
}
`;
const asks = (name) => `  let ${name} = infer_each(d.rows, as: Got, give: x => x.text, prompt: "Read it.")
  ignore(${name}.done, "made up")
  ignore(${name}.failed, "made up")`;
const inText = (name, rules, body, expect) => ({ name, rules, text: INFER.replace("BODY", body), expect: { steps: JSON.stringify(expect) } });
const named = {
  file: "lock/steps.json",
  about: "The names of the steps that call a model, in the order of the text. `steps` is a JSON list as a text.",
  run: (x) => ({ steps: JSON.stringify(l.modelSteps(readProgramText(x.text))) }),
  cases: [
    inText("one step", ["LOCK-57"], `${asks("read")}\n  1`, ["read"]),
    inText("two steps, not in the order of their names", ["LOCK-57"], `${asks("second")}\n${asks("first")}\n  1`, ["second", "first"]),
    inText("a step inside a branch", ["LOCK-57"], `${asks("read")}\n  if more {\n${asks("again")}\n  1\n  } else { 2 }`, ["read", "again"]),
    inText("one name in two branches", ["LOCK-57"], `  if more {\n${asks("read")}\n  1\n  } else {\n${asks("read")}\n  2\n  }`, ["read", "read"]),
  ],
};

const RUN = "00000000-0000-4000-8000-000000000001";
const OTHER_RUN = "00000000-0000-4000-8000-000000000002";
const S = (name, run, rows, sample_rows, more = {}) => ({ name, rules: ["LOCK-18"], run, rows, sample_rows, ...more });
const sample = {
  file: "lock/sample.json",
  about: "Which of the `rows` rows that nobody decided a run shows for a check. `shown` is a JSON list of their places, as a text.",
  run: (x) => ({ shown: JSON.stringify(l.sample(x.run, x.rows, x.sample_rows)) }),
  cases: [
    S("some of many rows", RUN, 300, 10),
    S("as many rows in another run", OTHER_RUN, 300, 10),
    S("one row more in the run", RUN, 301, 10),
    S("one row more in the setting", RUN, 300, 11),
    S("one of two rows", RUN, 2, 1),
    S("one of two rows in another run", OTHER_RUN, 2, 1),
    S("as many as there are", RUN, 5, 5, { expect: { shown: "[0,1,2,3,4]" } }),
    S("fewer than the setting", RUN, 3, 10, { expect: { shown: "[0,1,2]" } }),
    S("no row", RUN, 0, 10, { expect: { shown: "[]" } }),
    S("a setting of none", RUN, 10, 0, { expect: { shown: "[]" } }),
    S("the most that the setting allows", RUN, 1500, 1000),
  ],
};
{
  const shown = (n) => JSON.parse(sample.run(sample.cases[n]).shown);
  const first = (list) => list.every((x, i) => x === i);
  if ([0, 1, 3].some((n) => first(shown(n)) || shown(n).length !== sample.cases[n].sample_rows)) throw new Error("the sample is the first rows");
  if (JSON.stringify(shown(0)) === JSON.stringify(shown(1))) throw new Error("two runs show the same rows");
  if (!shown(0).every((x) => shown(3).includes(x))) throw new Error("a stricter setting shows other rows");
}

const separate = {
  file: "lock/separate.json",
  about: "K, B and T of one package with a model and a tariff.",
  run: (x) => {
    const b = { ...binding, model: x.model };
    l.checkBinding(b);
    l.checkTariff(x.tariff);
    return { K: b.package, B: c.digest(b), T: c.digest(x.tariff) };
  },
  cases: [
    { name: "a model and its tariff", rules: ["LOCK-61"], model: near, tariff, expect: { K } },
    { name: "a new tariff changes only T", rules: ["LOCK-61"], model: near, tariff: { ...tariff, as_of: "2026-12-26T00:00:00.000Z" }, expect: { K, B: c.digest({ ...binding, model: near }) } },
    { name: "a new model changes only B", rules: ["LOCK-50"], model: { ...near, model: "made-up-model-2" }, tariff, expect: { K, T: c.digest(tariff) } },
  ],
};

export const page = "lock.md";
export const schemas = ["lock.schema.json"];
export const groups = [files, packages, sources, libraries, closure, adapters, bindings, named, tariffs, settings, sample, separate];
