import { createHash, createPrivateKey, createPublicKey, sign } from "node:crypto";
import * as c from "./reference.mjs";
import { loadSchema, matches } from "./schema.mjs";

const bytesOf = (x) => (has(x, "base64") ? Buffer.from(x.base64, "base64") : Buffer.from(x.input, "utf8"));
const has = c.has;
const b64 = (...bytes) => Buffer.from(bytes).toString("base64");
const deep = (n) => "[".repeat(n) + "]".repeat(n);

const read = {
  file: "canonical/read.json",
  about: "Bytes and the canonical text of the value they hold. `base64` stands in for `input` where the bytes are not text.",
  run: (x) => ({ canonical: c.write(c.parse(bytesOf(x))) }),
  cases: [
    { name: "white space and member order go", rules: ["CAN-2", "CAN-10"], input: ' { "b" : 1 ,\r\n\t"a":[ true,false , null ] } ', expect: { canonical: '{"a":[true,false,null],"b":1}' } },
    { name: "invalid UTF-8", rules: ["CAN-1"], base64: b64(0x22, 0xff, 0x22), refused: "invalid_utf8" },
    { name: "a surrogate written in UTF-8", rules: ["CAN-1"], base64: b64(0x22, 0xed, 0xa0, 0x80, 0x22), refused: "invalid_utf8" },
    { name: "an overlong form", rules: ["CAN-1"], base64: b64(0x22, 0xc0, 0xaf, 0x22), refused: "invalid_utf8" },
    { name: "a byte order mark", rules: ["CAN-1"], base64: b64(0xef, 0xbb, 0xbf, 0x31), refused: "byte_order_mark" },
    { name: "no value", rules: ["CAN-2"], input: "", refused: "syntax" },
    { name: "two values", rules: ["CAN-2"], input: "1 2", refused: "syntax" },
    { name: "a trailing comma", rules: ["CAN-2"], input: "[1,]", refused: "syntax" },
    { name: "a comment", rules: ["CAN-2"], input: "1 // one", refused: "syntax" },
    { name: "a leading zero", rules: ["CAN-2"], input: "01", refused: "syntax" },
    { name: "a leading plus", rules: ["CAN-2"], input: "+1", refused: "syntax" },
    { name: "a raw tab in a string", rules: ["CAN-2"], input: '"a\tb"', refused: "syntax" },
    { name: "a no-break space outside a string", rules: ["CAN-2"], input: "\u00a01", refused: "syntax" },
    ...[
      ["a text that does not end", '"a'], ["an escape that JSON does not know", '"\\q"'], ["an escape of three digits", '"\\u12g4"'], ["a name without quotes", "{a:1}"], ["a name without its first quote", '{xa":1}'],
      ["a comma for a colon", '{"a",1}'], ["another sign between members", '{"a":1;"b":2}'], ["another sign between items", "[1;2]"],
      ["a name without its value", '{"a" 1}'], ["two members without a comma", '{"a":1 "b":2}'], ["two items without a comma", "[1 2]"],
    ].map(([name, input]) => ({ name, rules: ["CAN-2"], input, refused: "syntax" })),
    { name: "one name twice", rules: ["CAN-3"], input: '{"a":1,"a":1}', refused: "duplicate_name" },
    { name: "one name twice, once escaped", rules: ["CAN-3"], input: '{"a":1,"\\u0061":2}', refused: "duplicate_name" },
    { name: "__proto__ is a name like any other", rules: ["CAN-3"], input: '{"__proto__":1,"a":2}', expect: { canonical: '{"__proto__":1,"a":2}' } },
    { name: "__proto__ twice", rules: ["CAN-3"], input: '{"__proto__":1,"__proto__":2}', refused: "duplicate_name" },
    { name: "a lone high surrogate", rules: ["CAN-4"], input: '"\\ud83d"', refused: "lone_surrogate" },
    { name: "surrogates in the wrong order", rules: ["CAN-4"], input: '"\\ude00\\ud83d"', refused: "lone_surrogate" },
    { name: "a lone surrogate in a name", rules: ["CAN-4"], input: '{"\\udc00":1}', refused: "lone_surrogate" },
    { name: "an escaped pair is one character", rules: ["CAN-4", "CAN-11"], input: '"\\ud83d\\ude00"', expect: { canonical: '"\u{1f600}"' } },
    { name: "a fraction", rules: ["CAN-5"], input: "1.5", refused: "number_form" },
    { name: "a whole number with a point", rules: ["CAN-5"], input: "1.0", refused: "number_form" },
    { name: "an exponent", rules: ["CAN-5"], input: "1e3", refused: "number_form" },
    { name: "negative zero", rules: ["CAN-5"], input: "-0", refused: "number_form" },
    { name: "the greatest number", rules: ["CAN-6"], input: "9007199254740991", expect: { canonical: "9007199254740991" } },
    { name: "the least number", rules: ["CAN-6"], input: "-9007199254740991", expect: { canonical: "-9007199254740991" } },
    { name: "one above the greatest", rules: ["CAN-6"], input: "9007199254740992", refused: "number_range" },
    { name: "one below the least", rules: ["CAN-6"], input: "-9007199254740992", refused: "number_range" },
    { name: "depth 64", rules: ["CAN-7"], input: deep(64), expect: { canonical: deep(64) } },
    { name: "depth 65", rules: ["CAN-7"], input: deep(65), refused: "depth" },
    { name: "a number at depth 65", rules: ["CAN-7"], input: "[".repeat(64) + "1" + "]".repeat(64), refused: "depth" },
    { name: "names sort by UTF-16 code units, not by code points", rules: ["CAN-10"], input: '{"\\uffff":1,"\\ue000":2,"\u{1f600}":3,"\u00e9":4,"z":5,"":6,"B":7,"a":8,"10":9,"9":10}', expect: { canonical: '{"":6,"10":9,"9":10,"B":7,"a":8,"z":5,"\u00e9":4,"\u{1f600}":3,"\ue000":2,"\uffff":1}' } },
    { name: "short escapes", rules: ["CAN-11"], input: '"\\u0022\\u005c\\u002f\\u0008\\u0009\\u000a\\u000c\\u000d"', expect: { canonical: '"\\"\\\\/\\b\\t\\n\\f\\r"' } },
    { name: "other control characters, and DEL as it is", rules: ["CAN-11"], input: '"\\u0000\\u001F\\u007f\\u2028"', expect: { canonical: '"\\u0000\\u001f\u007f\u2028"' } },
    { name: "a letter and its decomposed form stay apart", rules: ["CAN-12"], input: '{"\u00e9":1,"e\\u0301":2}', expect: { canonical: '{"e\u0301":2,"\u00e9":1}' } },
  ],
};

const bytes = {
  file: "canonical/bytes.json",
  about: "Bytes that a format calls canonical.",
  run: (x) => ({ canonical: c.write(c.readCanonical(bytesOf(x))) }),
  cases: [
    { name: "canonical", rules: ["CAN-13"], input: '{"a":1,"b":"\u015f"}', expect: { canonical: '{"a":1,"b":"\u015f"}' } },
    { name: "a space", rules: ["CAN-13"], input: '{"a": 1}', refused: "not_canonical" },
    { name: "members out of order", rules: ["CAN-13"], input: '{"b":1,"a":1}', refused: "not_canonical" },
    { name: "an escape that is not needed", rules: ["CAN-13"], input: '"\\u0061"', refused: "not_canonical" },
    { name: "an upper case hex digit", rules: ["CAN-13"], input: '"\\u001F"', refused: "not_canonical" },
    { name: "a line break at the end", rules: ["CAN-13"], input: "1\n", refused: "not_canonical" },
  ],
};

const origin = { input: "slips", name: "01.txt" };
const zeros = "0".repeat(64);
const max = "170141183460469231731687303715884105727";
const over = "170141183460469231731687303715884105728";
const schema = loadSchema("canonical.schema.json");
const SHAPE = new Set(["unknown_tag", "tag_shape", "field_name", "decimal_form", "decimal_scale", "digest", "origin"]);
const values = {
  file: "canonical/values.json",
  about: "Values of the language, with the digest of their commitment for the purpose `test` and a salt of zeros.",
  run: (x) => {
    c.checkValue(x.value);
    return { canonical: c.write(x.value), commitment: c.digest(c.commitment("test", zeros, x.value)) };
  },
  also: (x, reason) => {
    const ok = matches(schema, x.value);
    if (!reason && !ok) return "the schema refuses a valid value";
    if (reason && SHAPE.has(reason) && ok) return `the schema accepts a value refused as ${reason}`;
    return null;
  },
  cases: [
    { name: "Bool, Int, Text", rules: ["CAN-43"], value: [true, -12, "\u0130\u015f"] },
    { name: "Dec", rules: ["CAN-20", "CAN-22"], value: [{ $dec: "0.5" }, { $dec: "-12" }, { $dec: "0" }, { $dec: "-0.05" }, { $dec: "100" }] },
    { name: "Dec with 18 digits after the point", rules: ["CAN-23"], value: { $dec: "0.000000000000000001" } },
    { name: "the greatest Dec", rules: ["CAN-23"], value: { $dec: max } },
    { name: "the least Dec at scale 18", rules: ["CAN-23"], value: { $dec: `-${max.slice(0, -18)}.${max.slice(-18)}` } },
    { name: "Money in currencies of 2, 0 and 3 digits", rules: ["CAN-24"], value: [{ $money: "750.5", $currency: "TRY" }, { $money: "-1200", $currency: "JPY" }, { $money: "1.125", $currency: "KWD" }] },
    { name: "Currency", rules: ["CAN-20", "CAN-25"], value: { $currency: "USD" } },
    { name: "Date and Month", rules: ["CAN-26"], value: [{ $date: "2028-02-29" }, { $date: "2000-02-29" }, { $date: "0001-01-01" }, { $date: "9999-12-31" }, { $month: "2026-12" }] },
    { name: "an enum value", rules: ["CAN-20"], value: { $enum: "Choice.pay" } },
    { name: "None, Some and Some(None)", rules: ["CAN-20"], value: [null, { $some: 1 }, { $some: null }] },
    { name: "a record", rules: ["CAN-21"], value: { total: { $money: "10", $currency: "EUR" }, code: "A-1" } },
    { name: "a row with origins", rules: ["CAN-27", "CAN-28"], value: { $row: { code: "A-1" }, $source: [{ input: "shipments", name: "list.xlsx", part: "Sevkiyat", row: 12 }, origin] } },
    { name: "a SourceRef", rules: ["CAN-27"], value: { $source: [origin] } },
    { name: "unaccepted model output", rules: ["CAN-28"], value: { $inferred: { code: "A-1", fee: { $some: { $money: "1", $currency: "TRY" } } } } },
    { name: "a Receipt", rules: ["CAN-20"], value: { $receipt: { bytes: 4096, digest: `sha256:${zeros}`, file: "freight-2026-12.xlsx", output: "reports" } } },
    { name: "an unknown tag", rules: ["CAN-20"], value: { $time: "10:00" }, refused: "unknown_tag" },
    { name: "a tag beside a field", rules: ["CAN-20"], value: { $dec: "1", a: 1 }, refused: "tag_shape" },
    { name: "two tags that do not belong together", rules: ["CAN-20"], value: { $dec: "1", $some: 1 }, refused: "tag_shape" },
    { name: "Money without a currency", rules: ["CAN-20"], value: { $money: "1" }, refused: "tag_shape" },
    { name: "a Dec as a number", rules: ["CAN-20"], value: { $dec: 1 }, refused: "tag_shape" },
    { name: "an enum value without its type", rules: ["CAN-20"], value: { $enum: "pay" }, refused: "tag_shape" },
    { name: "a field with a capital", rules: ["CAN-21"], value: { Code: 1 }, refused: "field_name" },
    { name: "a field outside ASCII", rules: ["CAN-21"], value: { "\u00fccret": 1 }, refused: "field_name" },
    { name: "a field of 65 characters", rules: ["CAN-21"], value: { ["a".repeat(65)]: 1 }, refused: "field_name" },
    ...["0.50", "00.5", ".5", "5.", "2.0", "-0", "-0.0", "+1", "1e3", "1,5", " 1", "", "\u0661"].map((t) => ({
      name: `decimal text ${JSON.stringify(t)}`, rules: ["CAN-22"], value: { $dec: t }, refused: "decimal_form",
    })),
    { name: "19 digits after the point", rules: ["CAN-23"], value: { $dec: "0.0000000000000000001" }, refused: "decimal_scale" },
    { name: "one above the greatest Dec", rules: ["CAN-23"], value: { $dec: over }, refused: "decimal_range" },
    { name: "one below the least Dec at scale 18", rules: ["CAN-23"], value: { $dec: `-${over.slice(0, -18)}.${over.slice(-18)}` }, refused: "decimal_range" },
    { name: "half a kuru\u015f", rules: ["CAN-24"], value: { $money: "1.005", $currency: "TRY" }, refused: "money_scale" },
    { name: "a part of a yen", rules: ["CAN-24"], value: { $money: "0.5", $currency: "JPY" }, refused: "money_scale" },
    { name: "Money with a zero at the end", rules: ["CAN-24"], value: { $money: "750.50", $currency: "TRY" }, refused: "decimal_form" },
    { name: "a currency that does not exist", rules: ["CAN-25"], value: { $currency: "ABC" }, refused: "currency" },
    { name: "a metal is not a currency", rules: ["CAN-25"], value: { $money: "1", $currency: "XAU" }, refused: "currency" },
    { name: "a currency in lower case", rules: ["CAN-25"], value: { $currency: "try" }, refused: "currency" },
    ...["2026-02-29", "1900-02-29", "2026-04-31", "2028-04-31", "2026-13-01", "2026-00-10", "2026-01-00", "0000-01-01", "2026-1-1", "31.12.2026", "2026-12-31Z"].map((t) => ({
      name: `date ${t}`, rules: ["CAN-26"], value: { $date: t }, refused: "date",
    })),
    ...["2026-13", "2026-00", "2026-1", "0000-01"].map((t) => ({
      name: `month ${t}`, rules: ["CAN-26"], value: { $month: t }, refused: "month",
    })),
    { name: "no origin", rules: ["CAN-27"], value: { $source: [] }, refused: "origin" },
    { name: "one origin twice", rules: ["CAN-27"], value: { $source: [origin, origin] }, refused: "origin" },
    { name: "row 0", rules: ["CAN-27"], value: { $source: [{ ...origin, row: 0 }] }, refused: "origin" },
    { name: "an origin with a path", rules: ["CAN-27"], value: { $source: [{ ...origin, path: "made-up" }] }, refused: "origin" },
    { name: "an input that is no name", rules: ["CAN-27"], value: { $source: [{ ...origin, input: "Slips 1" }] }, refused: "origin" },
    { name: "a file without a name", rules: ["CAN-27"], value: { $source: [{ ...origin, name: "" }] }, refused: "origin" },
    { name: "a part that is a number", rules: ["CAN-27"], value: { $source: [{ ...origin, part: 1 }] }, refused: "origin" },
    { name: "a Receipt without its size", rules: ["CAN-20"], value: { $receipt: { digest: `sha256:${zeros}`, file: "a.csv", output: "reports" } }, refused: "tag_shape" },
    { name: "a Receipt of less than nothing", rules: ["CAN-20"], value: { $receipt: { bytes: -1, digest: `sha256:${zeros}`, file: "a.csv", output: "reports" } }, refused: "tag_shape" },
    { name: "a Receipt of an output that is no name", rules: ["CAN-20"], value: { $receipt: { bytes: 1, digest: `sha256:${zeros}`, file: "a.csv", output: "Reports 1" } }, refused: "tag_shape" },
    { name: "a Receipt without a digest of its file", rules: ["CAN-20", "CAN-42"], value: { $receipt: { bytes: 1, digest: "made-up", file: "a.csv", output: "reports" } }, refused: "digest" },
    { name: "a Receipt of a file without a name", rules: ["CAN-20"], value: { $receipt: { bytes: 1, digest: `sha256:${zeros}`, file: "", output: "reports" } }, refused: "tag_shape" },
    { name: "a Receipt whose size is a text", rules: ["CAN-20"], value: { $receipt: { bytes: "1", digest: `sha256:${zeros}`, file: "a.csv", output: "reports" } }, refused: "tag_shape" },
    { name: "a Receipt with another member", rules: ["CAN-20"], value: { $receipt: { bytes: 1, digest: `sha256:${zeros}`, file: "a.csv", output: "reports", path: "made-up" } }, refused: "tag_shape" },
    { name: "a row that is a list", rules: ["CAN-28"], value: { $row: [1], $source: [origin] }, refused: "tag_shape" },
    { name: "a row that is a tagged value", rules: ["CAN-28"], value: { $row: { $dec: "1" }, $source: [origin] }, refused: "tag_shape" },
    { name: "model output marked twice", rules: ["CAN-28"], value: { $inferred: { $inferred: 1 } }, refused: "tag_shape" },
  ],
};

const times = {
  file: "canonical/times.json",
  about: "Points in time in a document.",
  run: (x) => (c.time(x.time), {}),
  cases: [
    { name: "UTC with milliseconds", rules: ["CAN-29"], time: "2026-12-25T10:00:00.000Z" },
    { name: "the first point in time", rules: ["CAN-29"], time: "0001-01-01T00:00:00.000Z" },
    { name: "the last point in time", rules: ["CAN-29"], time: "9999-12-31T23:59:59.999Z" },
    ...["2026-12-25T10:00:00Z", "2026-12-25T10:00:00.000+03:00", "2026-12-25T24:00:00.000Z", "2026-12-31T23:59:60.000Z", "2026-02-30T10:00:00.000Z", "2026-12-25 10:00:00.000Z", "2026-12-25T10:00:00.000z", "0000-01-01T00:00:00.000Z", "0000-12-31T23:59:59.999Z", "10000-01-01T00:00:00.000Z", "+010000-01-01T00:00:00.000Z", "now"].map((t) => ({
      name: t, rules: ["CAN-29"], time: t, refused: "time",
    })),
  ],
};

const outside = {
  file: "canonical/outside.json",
  about: "JSON text from a model, an adapter or a file. `as` is the type the number is read as.",
  run: (x) => {
    const strict = (name) => name.startsWith("$") && c.refuse("reserved_name", name);
    const number = x.as === "Int" ? c.outsideInteger : (l) => c.object([["$dec", c.outsideDecimal(l)]]);
    return { canonical: c.write(c.parse(Buffer.from(x.input, "utf8"), { number, name: strict })) };
  },
  cases: [
    ...[["1.50", "1.5"], ["1e3", "1000"], ["-0.0", "0"], ["0e999999999999", "0"], ["0.1", "0.1"], ["-12.340E1", "-123.4"], ["1.5e-3", "0.0015"], ["100", "100"], ["9007199254740993", "9007199254740993"], ["1e-18", "0.000000000000000001"], [`${max}.0`, max]].map(([i, d]) => ({
      name: `${i} as Dec`, rules: ["CAN-30"], as: "Dec", input: i, expect: { canonical: `{"$dec":"${d}"}` },
    })),
    { name: "a digit that a double would lose", rules: ["CAN-30"], as: "Dec", input: "0.10000000000000001", expect: { canonical: '{"$dec":"0.10000000000000001"}' } },
    { name: "1e-19 as Dec", rules: ["CAN-31"], as: "Dec", input: "1e-19", refused: "decimal_scale" },
    { name: "1e39 as Dec", rules: ["CAN-31"], as: "Dec", input: "1e39", refused: "decimal_range" },
    { name: "a very large exponent", rules: ["CAN-31"], as: "Dec", input: "1e999999999999", refused: "decimal_range" },
    { name: "a very small exponent", rules: ["CAN-31"], as: "Dec", input: "1e-999999999999", refused: "decimal_scale" },
    { name: "5.0 as Int", rules: ["CAN-32"], as: "Int", input: "5.0", expect: { canonical: "5" } },
    { name: "5.5 as Int", rules: ["CAN-32"], as: "Int", input: "5.5", refused: "not_whole" },
    { name: "a very large exponent as Int", rules: ["CAN-32"], as: "Int", input: "1e999999999999", refused: "number_range" },
    { name: "a very small exponent as Int", rules: ["CAN-32"], as: "Int", input: "1e-999999999999", refused: "not_whole" },
    { name: "2^53 as Int", rules: ["CAN-32"], as: "Int", input: "9007199254740992", refused: "number_range" },
    { name: "an outside object that poses as a tagged value", rules: ["CAN-33"], as: "Dec", input: '{"a":{"$dec":"1"}}', refused: "reserved_name" },
    { name: "the same, escaped", rules: ["CAN-33"], as: "Dec", input: '{"\\u0024some":1}', refused: "reserved_name" },
  ],
};

const commitments = {
  file: "canonical/commitments.json",
  about: "Commitment documents as text.",
  run: (x) => {
    const d = c.parse(Buffer.from(x.input, "utf8"));
    c.readCommitment(d);
    return { digest: c.digest(d) };
  },
  cases: [
    { name: "a commitment", rules: ["CAN-40", "CAN-43"], input: `{"format":"mandate/commitment/1.0","of":"answer","salt":"${"0f".repeat(32)}","value":"made-up"}` },
    { name: "another salt gives another digest", rules: ["CAN-43"], input: `{"format":"mandate/commitment/1.0","of":"answer","salt":"${"1f".repeat(32)}","value":"made-up"}` },
    { name: "another purpose gives another digest", rules: ["CAN-43"], input: `{"format":"mandate/commitment/1.0","of":"payload","salt":"${"0f".repeat(32)}","value":"made-up"}` },
    { name: "a member the format does not define", rules: ["CAN-8"], input: `{"format":"mandate/commitment/1.0","note":"x","of":"answer","salt":"${"0f".repeat(32)}","value":1}`, refused: "unknown_field" },
    { name: "a member missing", rules: ["CAN-8"], input: '{"format":"mandate/commitment/1.0","of":"answer","value":1}', refused: "missing_field" },
    { name: "a document that is a list", rules: ["CAN-8"], input: "[]", refused: "wrong_shape" },
    { name: "a document without its format", rules: ["CAN-9"], input: `{"of":"answer","salt":"${"0f".repeat(32)}","value":1}`, refused: "missing_field" },
    { name: "a purpose that is no name", rules: ["CAN-8"], input: `{"format":"mandate/commitment/1.0","of":"An answer","salt":"${"0f".repeat(32)}","value":1}`, refused: "wrong_shape" },
    { name: "a salt of 31 bytes", rules: ["CAN-8"], input: `{"format":"mandate/commitment/1.0","of":"answer","salt":"${"0f".repeat(31)}","value":1}`, refused: "wrong_shape" },
    { name: "a later format", rules: ["CAN-9"], input: `{"format":"mandate/commitment/2.0","of":"answer","salt":"${"0f".repeat(32)}","value":1}`, refused: "unsupported_format" },
  ],
};

const digests = {
  file: "canonical/digests.json",
  about: "`document` is hashed under its format name, `bytes` as raw UTF-8 text, and `digest` is only checked for its form.",
  run: (x) => {
    if (has(x, "document")) return { digest: c.digest(x.document) };
    if (has(x, "bytes")) return { digest: c.rawDigest(Buffer.from(x.bytes, "utf8")) };
    c.checkDigest(x.digest);
    return {};
  },
  cases: [
    { name: "a document", rules: ["CAN-40"], document: { format: "mandate/test/1.0", b: [1, "\u00e9"], a: { "\u{1f600}": null } } },
    { name: "the same content under another name", rules: ["CAN-40"], document: { format: "mandate/other/1.0", b: [1, "\u00e9"], a: { "\u{1f600}": null } } },
    { name: "raw bytes, the FIPS 180-4 example", rules: ["CAN-41"], bytes: "abc", expect: { digest: "sha256:ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad" } },
    { name: "the form of a digest", rules: ["CAN-42"], digest: `sha256:${zeros}` },
    { name: "upper case", rules: ["CAN-42"], digest: `sha256:${"A".repeat(64)}`, refused: "digest" },
    { name: "no prefix", rules: ["CAN-42"], digest: zeros, refused: "digest" },
    { name: "63 digits", rules: ["CAN-42"], digest: `sha256:${zeros.slice(1)}`, refused: "digest" },
  ],
};

export function testKey(word) {
  const seed = createHash("sha256").update(word).digest();
  const key = createPrivateKey({
    key: Buffer.concat([Buffer.from("302e020100300506032b657004220420", "hex"), seed]),
    format: "der",
    type: "pkcs8",
  });
  const spki = createPublicKey(key).export({ format: "der", type: "spki" });
  return { publicKey: spki.toString("base64url"), sign: (d) => sign(null, c.signedBytes(d), key).toString("base64url") };
}
const signer = testKey("made-up signer");
const statement = { format: "mandate/test/1.0", at: "2026-12-25T10:00:00.000Z" };
const good = signer.sign(statement);
const flip = (t) => {
  const b = Buffer.from(t, "base64url");
  b[0] ^= 1;
  return b.toString("base64url");
};
const addOrder = (t) => {
  const b = Buffer.from(t, "base64url");
  let s = BigInt(`0x${Buffer.from(b.subarray(32)).reverse().toString("hex")}`) + 2n ** 252n + 27742317777372353535851937790883648493n;
  for (let i = 32; i < 64; i++, s >>= 8n) b[i] = Number(s & 255n);
  return b.toString("base64url");
};
const { ORDER, add, bytes32, decode, encode, little, times: multiply } = c.curve;
const hash = (...parts) => createHash("sha512").update(Buffer.concat(parts)).digest();
const base = decode(Buffer.concat([Buffer.from([0x58]), Buffer.alloc(31, 0x66)]));
const secret = (word) => {
  const h = hash(createHash("sha256").update(word).digest()).subarray(0, 32);
  h[0] &= 248;
  h[31] = (h[31] & 127) | 64;
  return little(h);
};
const raw = (t) => Buffer.from(t, "base64url").subarray(12);
const spki = (point) => Buffer.concat([Buffer.from("302a300506032b6570032100", "hex"), point]).toString("base64url");
const crafted = (key, commit, r, a) => {
  const k = little(hash(commit, key, c.signedBytes(statement))) % ORDER;
  return { public_key: spki(key), statement, signature: Buffer.concat([commit, bytes32((r + k * a) % ORDER)]).toString("base64url") };
};
const ours = raw(signer.publicKey);
const own = secret("made-up signer");
if (!encode(multiply(base, own)).equals(ours)) throw new Error("the curve is wrong");
const seven = multiply(base, 7n);
const NEUTRAL = bytes32(1n);
const signatures = {
  file: "canonical/signatures.json",
  about: "Ed25519 signatures over a statement.",
  run: (x) => {
    c.verifyEd25519(x.public_key, x.signature, x.statement);
    return {
      signed_bytes: c.signedBytes(x.statement).toString("base64url"),
      key_id: c.rawDigest(c.fromBase64url(x.public_key)),
    };
  },
  cases: [
    { name: "a valid signature", rules: ["CAN-50", "CAN-51", "CAN-52", "CAN-53"], public_key: signer.publicKey, statement, signature: good },
    { name: "one member of the statement changed", rules: ["CAN-50"], public_key: signer.publicKey, statement: { ...statement, at: "2026-12-25T10:00:00.001Z" }, signature: good, refused: "signature_invalid" },
    { name: "the format name changed", rules: ["CAN-50"], public_key: signer.publicKey, statement: { ...statement, format: "mandate/other/1.0" }, signature: good, refused: "signature_invalid" },
    { name: "one bit of the signature changed", rules: ["CAN-53"], public_key: signer.publicKey, statement, signature: flip(good), refused: "signature_invalid" },
    { name: "the group order added to S", rules: ["CAN-53"], public_key: signer.publicKey, statement, signature: addOrder(good), refused: "signature_invalid" },
    { name: "a public key of small order, which signs everything", rules: ["CAN-55"], ...crafted(NEUTRAL, encode(seven), 7n, 0n), refused: "signature_invalid" },
    { name: "a public key whose y is not below the prime", rules: ["CAN-55"], ...crafted(bytes32(2n ** 255n - 18n), encode(seven), 7n, 0n), refused: "signature_invalid" },
    { name: "an R of small order", rules: ["CAN-55"], ...crafted(ours, NEUTRAL, 0n, own), refused: "signature_invalid" },
    { name: "valid only in the form with the cofactor", rules: ["CAN-55"], ...crafted(ours, encode(add(seven, [0n, 2n ** 255n - 20n])), 7n, own), refused: "signature_invalid" },
    { name: "the same signature without the added point", rules: ["CAN-55"], ...crafted(ours, encode(seven), 7n, own) },
    { name: "a key without its SPKI header", rules: ["CAN-53"], public_key: Buffer.from(signer.publicKey, "base64url").subarray(12).toString("base64url"), statement, signature: good, refused: "signature_invalid" },
    { name: "a signature of 63 bytes", rules: ["CAN-53"], public_key: signer.publicKey, statement, signature: Buffer.from(good, "base64url").subarray(0, 63).toString("base64url"), refused: "signature_invalid" },
    { name: "padding", rules: ["CAN-51"], public_key: signer.publicKey, statement, signature: `${good}==`, refused: "base64url" },
    { name: "the plain base64 alphabet", rules: ["CAN-51"], public_key: signer.publicKey, statement, signature: `+${good.slice(1)}`, refused: "base64url" },
    { name: "an unused bit that is set", rules: ["CAN-51"], public_key: signer.publicKey, statement, signature: good.slice(0, -1) + { A: "B", Q: "R", g: "h", w: "x" }[good.at(-1)], refused: "base64url" },
  ],
};

export const page = "canonical.md";
export const schemas = ["canonical.schema.json"];
export const groups = [read, bytes, values, times, outside, commitments, digests, signatures];
