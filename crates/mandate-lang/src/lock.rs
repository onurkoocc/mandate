//! The portable part of a file and the package it makes, by
//! `spec/v1/lock.md`.

use std::collections::{BTreeMap, BTreeSet};

use mandate_runtime::{Fault, Json};

use crate::adapter::isolation;
use crate::canonical::{
    Digest, base64url_of, digest, digest_of, raw_digest, signed_bytes, time_of,
};
use crate::ir::{At, Named, Program};
use crate::node::{
    MAX_BYTES, MAX_DEPTH, MAX_INT, Node, Result, depth, fault, sorted, too_deep, too_large,
    unsupported_feature,
};
use crate::place::Problem;
use crate::read::{json, read_node};
use crate::refusal::shown;
use crate::write::{object, program_digest, text, to_json};
use crate::{Checked, Refusal, check, library, names, read_text, signature};

const PORTABLE: &str = "mandate/portable/1.0";
const PACKAGE: &str = "mandate/package/1.0";
const PREPARER: &str = "mandate/preparer/1.0";
const SOURCE: &str = "mandate/source/1.0";
const LIBRARY: &str = "mandate/library/1.0";
const SAMPLE: &str = "mandate/sample/1.0";
const LINE: &str = "--- mandate portable 1.0";
const ANY_LINE: &[u8] = b"--- mandate";

/// A library or an adapter that a package names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pin {
    /// Its version.
    pub version: String,
    /// The digest of the library, or of the adapter's manifest.
    pub digest: Digest,
}

/// What happens when the model changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Retest {
    /// The run ends; a later release may run the saved tests again first.
    Auto,
    /// The run ends.
    Stop,
}

/// The protection settings (LOCK-13).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Assurance {
    /// How many first runs show every result to a person before writing.
    pub supervised_runs: u64,
    /// How many rows decided without a person are shown in each run.
    pub sample_rows: u64,
    /// What happens when the model changes.
    pub retest: Retest,
}

impl Assurance {
    /// Reads the three settings.
    ///
    /// # Errors
    ///
    /// Any difference from their shape.
    pub fn read(json: &Json) -> Result<Assurance> {
        assurance(&Node::new(json))
    }

    /// The setting that is stricter in each of the two (LOCK-14).
    #[must_use]
    pub fn strictest(self, other: Assurance) -> Assurance {
        Assurance {
            supervised_runs: self.supervised_runs.max(other.supervised_runs),
            sample_rows: self.sample_rows.max(other.sample_rows),
            retest: self.retest.max(other.retest),
        }
    }

    /// The settings as a document writes them.
    #[must_use]
    pub fn to_json(self) -> Json {
        let retest = match self.retest {
            Retest::Auto => "auto",
            Retest::Stop => "stop",
        };
        object([
            ("retest", text(retest)),
            ("sample_rows", Json::Number(self.sample_rows.to_string())),
            (
                "supervised_runs",
                Json::Number(self.supervised_runs.to_string()),
            ),
        ])
    }
}

/// The signature of one who prepared the file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Preparer {
    /// When it was signed.
    pub at: String,
    /// The SPKI bytes of the key.
    pub public_key: Vec<u8>,
    /// The signature.
    pub signature: Vec<u8>,
}

impl Preparer {
    /// The id of the key (CAN-52).
    #[must_use]
    pub fn key_id(&self) -> Digest {
        raw_digest(&self.public_key)
    }
}

/// The portable part of a file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Portable {
    /// The libraries, by name.
    pub libraries: BTreeMap<String, Pin>,
    /// The adapters, by name.
    pub adapters: BTreeMap<String, Pin>,
    /// The protection.
    pub assurance: Assurance,
    /// The package digest of the version before this one.
    pub lineage: Option<Digest>,
    /// Those who prepared the file, by key id.
    pub signatures: Vec<Preparer>,
}

impl Portable {
    /// Reads a portable part.
    ///
    /// # Errors
    ///
    /// Any difference from its shape, its order or its depth.
    pub fn read(json: &Json) -> Result<Portable> {
        portable(json, &Node::new(json))
    }

    /// The portable part as a document.
    #[must_use]
    pub fn to_json(&self) -> Json {
        let signatures = self
            .signatures
            .iter()
            .map(|s| {
                object([
                    ("at", text(&s.at)),
                    ("public_key", text(&base64url(&s.public_key))),
                    ("scheme", text("ed25519")),
                    ("signature", text(&base64url(&s.signature))),
                ])
            })
            .collect();
        object([
            ("format", text(PORTABLE)),
            ("libraries", pins_json(&self.libraries, "digest")),
            ("adapters", pins_json(&self.adapters, "manifest")),
            ("assurance", self.assurance.to_json()),
            ("isolation", text("defined")),
            ("lineage", digest_or_null(self.lineage.as_ref())),
            ("signatures", Json::List(signatures)),
        ])
    }

    /// The package digest K of `program` with this part (LOCK-20).
    #[must_use]
    pub fn package_digest(&self, program: &Digest) -> Digest {
        let document = object([
            ("format", text(PACKAGE)),
            ("program", text(program.as_str())),
            ("libraries", pins_json(&self.libraries, "digest")),
            ("adapters", pins_json(&self.adapters, "manifest")),
            ("assurance", self.assurance.to_json()),
            ("isolation", text("defined")),
        ]);
        digest(PACKAGE, &document)
    }

    /// The bytes that a preparer signs at the time `at` for the package
    /// `package`.
    #[must_use]
    pub fn statement(&self, package: &Digest, at: &str, key: &Digest) -> Vec<u8> {
        let document = object([
            ("format", text(PREPARER)),
            ("at", text(at)),
            ("key", text(key.as_str())),
            ("lineage", digest_or_null(self.lineage.as_ref())),
            ("package", text(package.as_str())),
        ]);
        signed_bytes(PREPARER, &document)
    }
}

fn digest_or_null(digest: Option<&Digest>) -> Json {
    digest.map_or(Json::Null, |d| text(d.as_str()))
}

fn pins_json(pins: &BTreeMap<String, Pin>, member: &str) -> Json {
    Json::Object(
        pins.iter()
            .map(|(name, pin)| {
                let pin = object([
                    (member, text(pin.digest.as_str())),
                    ("version", text(&pin.version)),
                ]);
                (name.clone(), pin)
            })
            .collect(),
    )
}

fn base64url(bytes: &[u8]) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let mut group = [0; 4];
        for (to, from) in group.iter_mut().skip(1).zip(chunk) {
            *to = *from;
        }
        let bits = u32::from_be_bytes(group);
        let shifts = [18, 12, 6, 0];
        for shift in shifts.iter().take(chunk.len().saturating_add(1)) {
            let index = usize::try_from(bits.wrapping_shr(*shift) & 63).unwrap_or(0);
            out.extend(LETTERS.get(index).map(|b| char::from(*b)));
        }
    }
    out
}

fn portable(json: &Json, node: &Node) -> Result<Portable> {
    if depth(json) > MAX_DEPTH {
        return Err(too_deep(node.at));
    }
    node.format(PORTABLE)?;
    node.only(&[
        "adapters",
        "assurance",
        "format",
        "isolation",
        "libraries",
        "lineage",
        "signatures",
    ])?;
    let signatures = node.need("signatures")?.list()?;
    let read: Vec<_> = signatures.iter().map(preparer).collect::<Result<_>>()?;
    let keys: Vec<_> = read
        .iter()
        .zip(signatures)
        .map(|(p, n)| (p.key_id(), n.at))
        .collect();
    sorted(keys.iter().map(|(key, at)| (key.as_str(), *at)))?;
    isolation(node)?;
    Ok(Portable {
        libraries: pins(node.need("libraries")?, "digest", is_library)?,
        adapters: pins(node.need("adapters")?, "manifest", is_adapter)?,
        assurance: assurance(node.need("assurance")?)?,
        lineage: node.need("lineage")?.unless_null(digest_of)?,
        signatures: read,
    })
}

pub(crate) fn is_adapter(name: &str) -> bool {
    names::is_path(name) && name.starts_with("adapters.")
}

fn is_library(name: &str) -> bool {
    names::is_path(name) && !name.starts_with("adapters.")
}

pub(crate) fn keyed<T>(
    node: &Node,
    form: fn(&str) -> bool,
    expected: &str,
    read: impl Fn(&Node) -> Result<T>,
) -> Result<BTreeMap<String, T>> {
    node.members()?
        .iter()
        .map(|(name, value)| {
            if !form(name) {
                return Err(value
                    .wrong(&format!("{expected} as the name of this member"))
                    .naming(name));
            }
            Ok((name.clone(), read(value)?))
        })
        .collect()
}

fn pins(node: &Node, member: &str, form: fn(&str) -> bool) -> Result<BTreeMap<String, Pin>> {
    keyed(
        node,
        form,
        "the dotted name of a library or adapter",
        |pin| {
            pin.only(&[member, "version"])?;
            Ok(Pin {
                version: version(pin)?,
                digest: digest_of(pin.need(member)?)?,
            })
        },
    )
}

pub(crate) fn version(node: &Node) -> Result<String> {
    node.need("version")?
        .shaped(names::is_version, names::VERSION)
        .map(str::to_owned)
}

fn assurance(node: &Node) -> Result<Assurance> {
    node.only_or_kept(
        &["retest", "sample_rows", "supervised_runs"],
        &[("question_rate", "question_rate"), ("shadow", "shadow")],
    )?;
    let retest = node.need("retest")?;
    if retest.text()? == "ask" {
        return Err(unsupported_feature("ask", retest.at));
    }
    Ok(Assurance {
        supervised_runs: node.need("supervised_runs")?.count(0, MAX_INT)?,
        sample_rows: node.need("sample_rows")?.count(0, 1000)?,
        retest: retest.one_of(&[("auto", Retest::Auto), ("stop", Retest::Stop)])?,
    })
}

fn preparer(node: &Node) -> Result<Preparer> {
    node.only(&["at", "public_key", "scheme", "signature"])?;
    let scheme = node.need("scheme")?;
    match scheme.text()? {
        "ed25519" => {}
        "webauthn" => return Err(unsupported_feature("webauthn", scheme.at)),
        other => {
            return Err(Refusal::new(
                "unknown_scheme",
                scheme.at,
                format!(
                    "This version knows only the scheme ed25519, not `{}`.",
                    shown(other)
                ),
            )
            .naming(other));
        }
    }
    Ok(Preparer {
        at: time_of(node.need("at")?)?,
        public_key: base64url_of(node.need("public_key")?)?,
        signature: base64url_of(node.need("signature")?)?,
    })
}

/// A library document (LOCK-30).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Library {
    /// Its name.
    pub name: String,
    /// Its version.
    pub version: String,
    /// The libraries it requires, with their digests.
    pub requires: BTreeMap<String, Digest>,
    /// Its modules, with their program digests.
    pub modules: BTreeMap<String, Digest>,
}

impl Library {
    /// `std.table` 1.0.0, whose functions the language itself carries out.
    #[must_use]
    pub fn std_table() -> Library {
        Library {
            name: "std.table".to_owned(),
            version: "1.0.0".to_owned(),
            requires: BTreeMap::new(),
            modules: BTreeMap::new(),
        }
    }

    /// Reads a library document.
    ///
    /// # Errors
    ///
    /// Any difference from its shape, or `intrinsics`.
    pub fn read(json: &Json) -> Result<Library> {
        let node = Node::new(json);
        node.format(LIBRARY)?;
        node.only(&[
            "format",
            "intrinsics",
            "modules",
            "name",
            "requires",
            "version",
        ])?;
        let name = node.need("name")?.shaped(names::is_path, names::PATH)?;
        let written = node.need("intrinsics")?;
        let listed: Vec<_> = written
            .list()?
            .iter()
            .map(Node::text)
            .collect::<Result<_>>()?;
        if listed != intrinsics(name) {
            return Err(Refusal::new(
                "intrinsics",
                written.at,
                "List exactly the functions of std.table, sorted; every other library has an empty list.",
            ));
        }
        let digests = |member| {
            keyed(
                node.need(member)?,
                names::is_path,
                "a dotted name",
                digest_of,
            )
        };
        Ok(Library {
            name: name.to_owned(),
            version: version(&node)?,
            requires: digests("requires")?,
            modules: digests("modules")?,
        })
    }

    /// The library as a document.
    #[must_use]
    pub fn to_json(&self) -> Json {
        let digests = |all: &BTreeMap<String, Digest>| {
            Json::Object(
                all.iter()
                    .map(|(name, d)| (name.clone(), text(d.as_str())))
                    .collect(),
            )
        };
        let intrinsics = intrinsics(&self.name).iter().map(|n| text(n)).collect();
        object([
            ("format", text(LIBRARY)),
            ("name", text(&self.name)),
            ("version", text(&self.version)),
            ("requires", digests(&self.requires)),
            ("modules", digests(&self.modules)),
            ("intrinsics", Json::List(intrinsics)),
        ])
    }

    /// The digest that a package pins.
    #[must_use]
    pub fn digest(&self) -> Digest {
        digest(LIBRARY, &self.to_json())
    }
}

fn intrinsics(name: &str) -> &'static [&'static str] {
    library::LIBRARIES
        .iter()
        .find(|(library, _)| name == "std.table" && *library == name)
        .map_or(&[], |(_, functions)| functions)
}

/// Whether the pins are exactly what `uses` and the required libraries name
/// (LOCK-11, LOCK-30, LOCK-32). `loaded` is what the reader has.
///
/// # Errors
///
/// `pin_missing`, `pin_unused` or `library_mismatch`.
pub fn check_pins<'a>(
    uses: impl IntoIterator<Item = &'a str>,
    portable: &Portable,
    loaded: &[Library],
) -> Result<()> {
    let refuse = |reason, name: &str, message: String| {
        Err(Refusal::new(reason, At(0), message).naming(name))
    };
    let mut wanted = BTreeSet::new();
    let mut queue: Vec<(String, Option<Digest>)> =
        uses.into_iter().map(|u| (u.to_owned(), None)).collect();
    while let Some((name, required)) = queue.pop() {
        let pins = if is_adapter(&name) {
            &portable.adapters
        } else {
            &portable.libraries
        };
        let Some(pin) = pins.get(&name) else {
            return refuse(
                "pin_missing",
                &name,
                format!("Lock the file again; it uses `{name}` but does not pin it."),
            );
        };
        if required.is_some_and(|digest| digest != pin.digest) {
            return refuse(
                "library_mismatch",
                &name,
                format!("Pin `{name}` with the digest that the library requiring it names."),
            );
        }
        if !wanted.insert(name.clone()) || is_adapter(&name) {
            continue;
        }
        let library = loaded
            .iter()
            .find(|l| l.name == name && l.version == pin.version && l.digest() == pin.digest);
        let Some(library) = library else {
            return refuse(
                "library_mismatch",
                &name,
                format!(
                    "Load `{name}` with the version and digest that the file pins; the one here is another."
                ),
            );
        };
        queue.extend(
            library
                .requires
                .iter()
                .map(|(name, digest)| (name.clone(), Some(digest.clone()))),
        );
    }
    let mut pinned = portable.libraries.keys().chain(portable.adapters.keys());
    match pinned.find(|name| !wanted.contains(*name)) {
        Some(name) => refuse(
            "pin_unused",
            name,
            format!("Remove the pin of `{name}`; nothing in the program uses it."),
        ),
        None => Ok(()),
    }
}

/// The places of the rows that the run `run` shows for a check, of `rows`
/// rows that nobody decided, at most `most` and in their order (LOCK-18).
#[must_use]
pub fn sample(run: &str, rows: usize, most: usize) -> Vec<usize> {
    if rows <= most {
        return (0..rows).collect();
    }
    let rank = |row: usize| {
        let row = Json::Number(row.to_string());
        let place = object([("format", text(SAMPLE)), ("row", row), ("run", text(run))]);
        digest(SAMPLE, &place)
    };
    let mut ranked: Vec<_> = (0..rows).map(|row| (rank(row), row)).collect();
    ranked.sort_by(|(a, _), (b, _)| a.as_str().cmp(b.as_str()));
    let mut shown: Vec<_> = ranked.into_iter().take(most).map(|(_, row)| row).collect();
    shown.sort_unstable();
    shown
}

/// A program with its portable part, checked as a whole.
#[derive(Clone, Debug)]
pub struct Package {
    /// The program.
    pub program: Program,
    /// What the checks learned about it.
    pub checked: Checked,
    /// Names of `use` lists that are never called.
    pub dropped: Vec<Named>,
    /// The portable part.
    pub portable: Portable,
    /// P.
    pub program_digest: Digest,
    /// K.
    pub package_digest: Digest,
}

/// The two parts of an `.mdt` file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Parts<'a> {
    /// The text of the program.
    pub program: &'a [u8],
    /// The line of the portable part, without its line end.
    pub portable: Option<&'a [u8]>,
    /// The offset of that line.
    pub portable_at: usize,
}

/// Divides an `.mdt` file at its portable part (LOCK-1 to LOCK-3).
///
/// # Errors
///
/// `unsupported_trailer`, `trailer` or `size`.
pub fn split(bytes: &[u8]) -> Result<Parts<'_>> {
    let mut start: usize = 0;
    for line in bytes.split_inclusive(|b| *b == b'\n') {
        let at = At(u32::try_from(start).unwrap_or(u32::MAX));
        let end = start.saturating_add(line.len());
        if !line.starts_with(ANY_LINE) {
            start = end;
            continue;
        }
        if without_line_end(line) != LINE.as_bytes() {
            let written = String::from_utf8_lossy(without_line_end(line)).into_owned();
            return Err(Refusal::new(
                "unsupported_trailer",
                at,
                format!(
                    "This version reads only a portable part that starts with the line `{LINE}`."
                ),
            )
            .naming(written));
        }
        let portable = without_line_end(bytes.get(end..).unwrap_or_default());
        if portable.is_empty() || portable.iter().any(|b| matches!(b, b'\n' | b'\r')) {
            return Err(Refusal::new(
                "trailer",
                at,
                "After this line write the portable part as one line of JSON, and nothing after it.",
            ));
        }
        if portable.len() > MAX_BYTES {
            return Err(too_large("The portable part"));
        }
        return Ok(Parts {
            program: bytes.get(..start).unwrap_or_default(),
            portable: Some(portable),
            portable_at: end,
        });
    }
    Ok(Parts {
        program: bytes,
        portable: None,
        portable_at: bytes.len(),
    })
}

fn without_line_end(line: &[u8]) -> &[u8] {
    match line.strip_suffix(b"\n") {
        Some(line) => line.strip_suffix(b"\r").unwrap_or(line),
        None => line,
    }
}

/// The text of a file: the program as it was written, then its portable part.
#[must_use]
pub fn join(program: &str, portable: &Portable) -> String {
    let end = if program.is_empty() || program.ends_with('\n') {
        ""
    } else {
        "\n"
    };
    format!(
        "{program}{end}{LINE}\n{}\n",
        portable.to_json().to_canonical()
    )
}

/// The two parts as one JSON document (LOCK-5).
#[must_use]
pub fn source(program: &Program, portable: &Portable) -> Json {
    object([
        ("format", text(SOURCE)),
        ("portable", portable.to_json()),
        ("program", to_json(program)),
    ])
}

/// Opens an `.mdt` file. `loaded` holds the libraries that the reader has.
///
/// # Errors
///
/// Everything that is refused in the first part of it that is not accepted;
/// `not_locked` for a program without a portable part.
pub fn open_file(bytes: &[u8], loaded: &[Library]) -> std::result::Result<Package, Vec<Problem>> {
    let here = |refusal| vec![Problem::in_text(bytes, refusal)];
    let parts = split(bytes).map_err(here)?;
    let reading = read_text(parts.program).map_err(here)?;
    let checked = check(&reading.program)
        .map_err(|all| all.into_iter().flat_map(here).collect::<Vec<_>>())?;
    let Some(written) = parts.portable else {
        let digest = program_digest(&reading.program);
        return Err(here(
            Refusal::new(
                "not_locked",
                At(0),
                "Lock this program before it runs; the file has no portable part.",
            )
            .naming(digest.as_str()),
        ));
    };
    let json = json(written).map_err(|mut refusal| {
        let start = u32::try_from(parts.portable_at).unwrap_or(u32::MAX);
        refusal.at = At(refusal.at.0.saturating_add(start));
        here(refusal)
    })?;
    if json.to_canonical().as_bytes() != written {
        return Err(vec![Problem::in_json(
            &json,
            fault(Fault::NotCanonical, At(0)),
        )]);
    }
    let whole = |refusal| vec![Problem::in_json(&json, refusal)];
    let portable = Portable::read(&json).map_err(whole)?;
    let package = finish(reading.program, checked, reading.dropped, portable, loaded);
    package.map_err(whole)
}

/// Opens the JSON form of the two parts.
///
/// # Errors
///
/// Everything that is refused in the first part of it that is not accepted.
pub fn open_source(bytes: &[u8], loaded: &[Library]) -> std::result::Result<Package, Vec<Problem>> {
    let json = json(bytes).map_err(|refusal| vec![Problem::in_text(bytes, refusal)])?;
    let here = |refusal| vec![Problem::in_json(&json, refusal)];
    let (program, portable) = read_source(&json).map_err(here)?;
    let checked =
        check(&program).map_err(|all| all.into_iter().flat_map(here).collect::<Vec<_>>())?;
    finish(program, checked, Vec::new(), portable, loaded).map_err(here)
}

fn read_source(json: &Json) -> Result<(Program, Portable)> {
    let node = Node::new(json);
    node.format(SOURCE)?;
    node.only(&["format", "portable", "program"])?;
    let part = |name| {
        let part = node.need(name)?;
        let json = match json {
            Json::Object(members) => members.get(name),
            _ => None,
        };
        let json = json.ok_or_else(|| part.wrong("an object"))?;
        if json.to_canonical().len() > MAX_BYTES {
            return Err(too_large(&format!("The member `{name}`")));
        }
        Ok((json, part))
    };
    let (program_json, program) = part("program")?;
    let (portable_json, portable_node) = part("portable")?;
    Ok((
        read_node(program_json, program)?,
        portable(portable_json, portable_node)?,
    ))
}

fn finish(
    program: Program,
    checked: Checked,
    dropped: Vec<Named>,
    portable: Portable,
    loaded: &[Library],
) -> Result<Package> {
    let uses = program.uses.iter().map(|u| u.from.as_str());
    check_pins(uses, &portable, loaded)?;
    let program_digest = program_digest(&program);
    let package_digest = portable.package_digest(&program_digest);
    for s in &portable.signatures {
        let key = s.key_id();
        let statement = portable.statement(&package_digest, &s.at, &key);
        if !signature::verify(&s.public_key, &s.signature, &statement) {
            return Err(Refusal::new(
                "signature_invalid",
                At(0),
                format!("Sign the file again; the signature of the key {key} does not cover what the file holds now."),
            )
            .naming(key.as_str()));
        }
    }
    Ok(Package {
        program,
        checked,
        dropped,
        portable,
        program_digest,
        package_digest,
    })
}
