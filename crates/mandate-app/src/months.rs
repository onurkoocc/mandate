//! The finished months that are kept to do them again, and what has to happen
//! with them before a program writes with another model.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use mandate_lang::canonical::raw_digest;
use mandate_lang::lock::Package;
use mandate_ledger::Tx;
use mandate_rehearse::{Kept, Sample};
use mandate_runtime::Json;

use crate::home::{Home, make_folder, put};
use crate::json::{NULL, get, list, number, object, text, word};
use crate::say::{Fail, harmless_name};
use crate::session::Session;
use crate::target::{goes_out, is_live, models};

/// What is kept beside every month and belongs to no sample.
#[derive(Clone, Debug)]
pub(crate) struct About {
    pub(crate) module: String,
    /// The parameters of the workflow.
    pub(crate) input: Json,
    /// The output whose file is compared.
    pub(crate) output: String,
    /// The name of that file.
    pub(crate) file: String,
    /// Whether an input is a folder.
    pub(crate) folders: BTreeMap<String, bool>,
    /// The digest of the map that a person read.
    pub(crate) map: String,
    /// Whether a person has read what lies in `base`.
    pub(crate) is_base_read: bool,
}

/// One month. Its files lie in its folder: `inputs`, and in `current` what a
/// person has seen and in `next` what they have not. `base` is there while
/// neither of them shows what the model did that the program was used with.
#[derive(Clone, Debug)]
pub(crate) struct Month {
    pub(crate) id: String,
    pub(crate) folder: PathBuf,
    pub(crate) about: About,
    pub(crate) current: Option<Sample>,
    pub(crate) next: Option<Sample>,
    pub(crate) base: Option<Sample>,
}

/// What a new result is laid beside.
pub(crate) struct Earlier<'m> {
    /// Its folder in the month.
    pub(crate) of: &'static str,
    pub(crate) sample: &'m Sample,
    pub(crate) is_read: bool,
}

/// What stands between a binding and a run that writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Standing {
    /// The model is the one that a person knows, or no real one is bound.
    Known,
    /// The model changed, and no month is there to try it with.
    NoMonth,
    /// The model changed, and a person has not seen the difference yet.
    Unseen,
}

pub(crate) fn hex_of(bytes: &[u8]) -> String {
    raw_digest(bytes).as_str().replace("sha256:", "")
}

fn short(bytes: &[u8]) -> String {
    hex_of(bytes).chars().take(12).collect()
}

/// The name of a month: the same files and parameters given to the same
/// program are the same month, however often the program is changed.
pub(crate) fn id_of(module: &str, input: &Json, inputs: &[Kept]) -> String {
    let mut all: Vec<Json> = inputs
        .iter()
        .map(|one| {
            object([
                ("input", word(&one.input)),
                ("name", word(&one.name)),
                ("sha256", word(&one.sha256)),
            ])
        })
        .collect();
    all.sort_by_key(Json::to_canonical);
    let whole = object([
        ("files", Json::List(all)),
        ("input", input.clone()),
        ("module", word(module)),
    ]);
    short(whole.to_canonical().as_bytes())
}

/// What a binding asks, without the name of a secret, which changes no answer.
pub(crate) fn asked_of(binding: &Json) -> Json {
    let bare = |model: &Json| {
        let mut model = model.clone();
        if let Json::Object(all) = &mut model {
            all.remove("secret");
        }
        model
    };
    match get(binding, "models_by_step") {
        Json::Object(steps) if !steps.is_empty() => {
            let steps = steps.iter().map(|(step, one)| (step.clone(), bare(one)));
            object([
                ("model", bare(get(binding, "model"))),
                ("models_by_step", Json::Object(steps.collect())),
            ])
        }
        _ => bare(get(binding, "model")),
    }
}

/// What [`asked_of`] gives, with the members of a binding.
fn whole(asked: &Json) -> Json {
    if get(asked, "models_by_step") == &NULL {
        object([("model", asked.clone())])
    } else {
        asked.clone()
    }
}

/// Whether a real model was asked, and no recorded answers.
pub(crate) fn is_real(asked: &Json) -> bool {
    is_live(&whole(asked))
}

/// The names of the models in what [`asked_of`] gives.
pub(crate) fn model_names(asked: &Json) -> String {
    let whole = whole(asked);
    let mut names: Vec<String> = models(&whole)
        .into_iter()
        .map(|one| {
            let revision = text(one, "revision");
            let revision: String = revision.chars().take(12).collect();
            let revision = if revision.is_empty() {
                revision
            } else {
                format!(" ({revision})")
            };
            harmless_name(&format!("{}{revision}", text(one, "model")))
        })
        .collect();
    names.dedup();
    if names.is_empty() {
        "no model".to_owned()
    } else {
        names.join(", ")
    }
}

impl About {
    fn read(json: &Json) -> About {
        About {
            module: text(json, "module").to_owned(),
            input: get(json, "input").clone(),
            output: text(json, "output").to_owned(),
            file: text(json, "file").to_owned(),
            folders: crate::json::members(get(json, "folders"))
                .map(|(name, one)| (name.to_owned(), one == &Json::Bool(true)))
                .collect(),
            map: text(json, "map").to_owned(),
            is_base_read: get(json, "is_base_read") == &Json::Bool(true),
        }
    }

    fn json(&self) -> Json {
        let folders = self.folders.iter();
        let folders = folders.map(|(name, is)| (name.clone(), Json::Bool(*is)));
        object([
            ("file", word(&self.file)),
            ("folders", Json::Object(folders.collect())),
            ("input", self.input.clone()),
            ("is_base_read", Json::Bool(self.is_base_read)),
            ("map", word(&self.map)),
            ("module", word(&self.module)),
            ("output", word(&self.output)),
        ])
    }
}

fn sample(folder: &Path) -> Result<Option<Sample>, Fail> {
    let path = folder.join("sample.json");
    match std::fs::read(&path) {
        Ok(bytes) => Sample::read(&bytes).map(Some).map_err(|fault| {
            Fail::new("damaged", format!("{} is damaged: {fault}", path.display()))
        }),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(Fail::storage(path.display(), &error)),
    }
}

fn folders(of: &Path) -> Vec<PathBuf> {
    let entries = std::fs::read_dir(of).into_iter().flatten().flatten();
    let mut all: Vec<PathBuf> = entries.map(|entry| entry.path()).collect();
    all.retain(|path| path.is_dir());
    all.sort();
    all
}

fn remove(folder: &Path) -> Result<(), Fail> {
    match std::fs::remove_dir_all(folder) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
            Err(Fail::storage(folder.display(), &error))
        }
        _ => Ok(()),
    }
}

/// Beside the months, so that it stays when one of them is forgotten.
const SIGNED: &str = "samples/signed.json";

impl Home {
    /// All kept months, or those of one program by its name.
    pub(crate) fn months(&self, module: Option<&str>) -> Result<Vec<Month>, Fail> {
        let mut out = Vec::new();
        for folder in folders(&self.place("samples")) {
            if let Some(month) = month_at(&folder)?
                && module.is_none_or(|module| module == month.about.module)
            {
                out.push(month);
            }
        }
        Ok(out)
    }

    pub(crate) fn month(&self, id: &str) -> Result<Option<Month>, Fail> {
        let is_id = id.len() == 12 && id.bytes().all(|b| b.is_ascii_hexdigit());
        if !is_id {
            return Ok(None);
        }
        month_at(&self.place("samples").join(id))
    }

    /// A month that has no files yet. What an earlier try left is removed.
    pub(crate) fn new_month(&self, id: &str, about: About) -> Result<Month, Fail> {
        let folder = self.place("samples").join(id);
        remove(&folder)?;
        make_folder(&folder)?;
        Ok(Month {
            id: id.to_owned(),
            folder,
            about,
            current: None,
            next: None,
            base: None,
        })
    }

    /// The approvals that were there when a person last read what a model does
    /// differently. None of them lets a run write with it.
    fn signed(&self, module: &str, asked: &Json) -> Result<Option<Vec<String>>, Fail> {
        let all = crate::home::load(&self.place(SIGNED))?.unwrap_or(NULL);
        let one = list(&all, "all")
            .iter()
            .find(|one| text(one, "module") == module && get(one, "model") == asked);
        Ok(one.map(|one| {
            let ids = list(one, "approvals").iter();
            let ids = ids.filter_map(crate::json::as_text);
            ids.map(str::to_owned).collect()
        }))
    }

    /// Every approval that lets no run write any more.
    pub(crate) fn uncounted(&self) -> Result<BTreeSet<String>, Fail> {
        let all = crate::home::load(&self.place(SIGNED))?.unwrap_or(NULL);
        let ids = list(&all, "all")
            .iter()
            .flat_map(|one| list(one, "approvals"));
        let ids = ids.filter_map(crate::json::as_text);
        Ok(ids.map(str::to_owned).collect())
    }

    fn save_signed(&self, module: &str, asked: &Json, approvals: &[String]) -> Result<(), Fail> {
        let _held = self.hold()?;
        let path = self.place(SIGNED);
        let old = crate::home::load(&path)?.unwrap_or(NULL);
        let others = list(&old, "all")
            .iter()
            .filter(|one| text(one, "module") != module || get(one, "model") != asked);
        let mut all: Vec<Json> = others.cloned().collect();
        all.push(object([
            (
                "approvals",
                Json::List(approvals.iter().map(word).collect()),
            ),
            ("model", asked.clone()),
            ("module", word(module)),
        ]));
        let all = object([("all", Json::List(all))]);
        put(&path, all.to_canonical().as_bytes())
    }
}

fn month_at(folder: &Path) -> Result<Option<Month>, Fail> {
    let old = folder.join("old");
    if old.is_dir() {
        let current = folder.join("current");
        if current.is_dir() {
            remove(&old)?;
        } else {
            std::fs::rename(&old, &current).map_err(|e| Fail::storage(current.display(), &e))?;
        }
    }
    let Some(about) = crate::home::load(&folder.join("about.json"))? else {
        return Ok(None);
    };
    let name = folder.file_name().unwrap_or_default();
    Ok(Some(Month {
        id: name.to_string_lossy().into_owned(),
        folder: folder.to_owned(),
        about: About::read(&about),
        current: sample(&folder.join("current"))?,
        next: sample(&folder.join("next"))?,
        base: sample(&folder.join("base"))?,
    }))
}

impl Month {
    pub(crate) fn save_about(&self) -> Result<(), Fail> {
        let about = self.about.json().to_canonical();
        put(&self.folder.join("about.json"), about.as_bytes())
    }

    /// A file of the sample that a person has seen, or of the one that they
    /// have not.
    pub(crate) fn file(&self, of: &str, name: &str) -> Result<Vec<u8>, Fail> {
        let path = self.folder.join(of).join(name);
        std::fs::read(&path).map_err(|e| Fail::storage(path.display(), &e))
    }

    /// Where the copy of an input is that a run reads.
    pub(crate) fn input(&self, input: &str) -> Option<PathBuf> {
        let folder = self.folder.join("inputs").join(input);
        if self.about.folders.get(input) == Some(&true) {
            return Some(folder);
        }
        let mut files = std::fs::read_dir(folder).ok()?.flatten();
        files.next().map(|entry| entry.path())
    }

    pub(crate) fn keep_input(&self, input: &str, name: &str, bytes: &[u8]) -> Result<(), Fail> {
        let folder = self.folder.join("inputs").join(input);
        make_folder(&folder)?;
        put(&folder.join(name), bytes)
    }

    pub(crate) fn make_input(&self, input: &str) -> Result<(), Fail> {
        make_folder(&self.folder.join("inputs").join(input))
    }

    /// The last result of a real model that a person has read.
    fn known(&self) -> Option<&Sample> {
        let base = self.base.as_ref().filter(|_| self.about.is_base_read);
        let current = self.current.as_ref();
        current.filter(|one| is_real(&one.model)).or(base)
    }

    /// What a new result is laid beside: for a real model the last one of a
    /// real model, if there is one.
    pub(crate) fn earlier(&self, new: &Sample) -> Option<Earlier<'_>> {
        let current = self.current.as_ref().map(|sample| Earlier {
            of: "current",
            sample,
            is_read: true,
        });
        let base = self.base.as_ref().map(|sample| Earlier {
            of: "base",
            sample,
            is_read: self.about.is_base_read,
        });
        let is_first = !is_real(&new.model)
            || base.is_none()
            || current
                .as_ref()
                .is_some_and(|current| is_real(&current.sample.model));
        if is_first { current.or(base) } else { base }
    }

    fn set_base(&mut self, of: &str, sample: Sample, is_read: bool) -> Result<(), Fail> {
        let result = self.file(of, "result")?;
        self.about.is_base_read = false;
        self.save_about()?;
        let folder = self.folder.join("base");
        remove(&folder)?;
        make_folder(&folder)?;
        put(&folder.join("result"), &result)?;
        put(&folder.join("sample.json"), sample.write().as_bytes())?;
        self.base = Some(sample);
        if is_read {
            self.about.is_base_read = true;
            self.save_about()?;
        }
        Ok(())
    }

    /// Keeps a sample that no person has seen. An unread one of the model that
    /// the program was `used` with stays, when nothing else shows what it did.
    pub(crate) fn keep_next(
        &mut self,
        sample: Sample,
        [map, key, result]: [&[u8]; 3],
        used: Option<&Json>,
    ) -> Result<(), Fail> {
        if let Some(next) = self.next.clone()
            && is_real(&next.model)
            && next.model != sample.model
            && self.known().is_none()
            && (self.base.is_none() || used == Some(&next.model))
        {
            self.set_base("next", next, false)?;
        }
        let folder = self.folder.join("next");
        remove(&folder)?;
        make_folder(&folder)?;
        for (name, bytes) in [("map", map), ("key", key), ("result", result)] {
            put(&folder.join(name), bytes)?;
        }
        put(&folder.join("sample.json"), sample.write().as_bytes())?;
        self.next = Some(sample);
        Ok(())
    }

    /// Keeps what a person said of it so far.
    pub(crate) fn save_next(&self, sample: &Sample) -> Result<(), Fail> {
        let path = self.folder.join("next").join("sample.json");
        put(&path, sample.write().as_bytes())
    }

    /// A person has seen what was new.
    pub(crate) fn seen(&mut self, sample: Sample) -> Result<(), Fail> {
        let is_new = is_real(&sample.model);
        if let Some(current) = self.current.clone()
            && is_real(&current.model)
            && !is_new
        {
            self.set_base("current", current, true)?;
        }
        let [current, next, old] = ["current", "next", "old"].map(|name| self.folder.join(name));
        put(&next.join("sample.json"), sample.write().as_bytes())?;
        self.save_about()?;
        let moved = |from: &Path, to: &Path| {
            std::fs::rename(from, to).map_err(|e| Fail::storage(to.display(), &e))
        };
        if current.is_dir() {
            moved(&current, &old)?;
        }
        moved(&next, &current)?;
        remove(&old)?;
        if is_new {
            remove(&self.folder.join("base"))?;
            self.base = None;
        }
        self.current = Some(sample);
        self.next = None;
        Ok(())
    }

    pub(crate) fn forget(&self) -> Result<(), Fail> {
        remove(&self.folder)
    }

    /// The month in numbers, which quote nothing of the table of the people.
    pub(crate) fn json(&self) -> Json {
        let newest = self.next.as_ref().or(self.current.as_ref());
        object([
            ("attempt", newest.map_or(NULL, |one| number(one.attempt))),
            ("blind", newest.map_or(NULL, |one| Json::Bool(one.blind))),
            (
                "key_wrong",
                newest.map_or(NULL, |one| number(one.key_wrong().len())),
            ),
            (
                "model",
                newest.map_or(NULL, |one| word(model_names(&one.model))),
            ),
            ("month", word(&self.id)),
            ("numbers", newest.map_or(NULL, |one| one.numbers.clone())),
            ("program", word(&self.about.module)),
            ("shown", Json::Bool(self.next.is_none())),
        ])
    }
}

/// What the last run asked that wrote, or was to write, with a real model for a
/// package, or for another version of the program when this one never did.
fn last_used(
    tx: &mut Tx<'_>,
    module: &str,
    package: &str,
) -> Result<Option<Json>, mandate_ledger::Error> {
    let mut last: Option<((bool, String), Json)> = None;
    let mut names: BTreeMap<String, bool> = BTreeMap::new();
    for info in tx.runs(None)? {
        let accepted = tx.run(&info.run)?.accepted().clone();
        if !matches!(text(&accepted, "mode"), "supervised" | "live") {
            continue;
        }
        let of = text(&accepted, "package").to_owned();
        let is_it = match names.get(&of) {
            Some(is_it) => *is_it,
            None => {
                let (_, program) = tx.package(&of)?;
                let is_it = text(&program, "module") == module;
                names.insert(of.clone(), is_it);
                is_it
            }
        };
        let binding = tx.binding(text(&accepted, "binding"))?;
        let Some(binding) = binding.filter(|binding| is_it && is_live(binding)) else {
            continue;
        };
        let events = tx.events(&info.run, 0)?;
        let at = events.first().map_or("", |(event, _)| text(event, "at"));
        let when = (of == package, at.to_owned());
        if last.as_ref().is_none_or(|(before, _)| *before <= when) {
            last = Some((when, asked_of(&binding)));
        }
    }
    Ok(last.map(|(_, asked)| asked))
}

impl Session {
    /// What a program was last used with, this version before others.
    pub(crate) fn used(&self, module: &str, package: &str) -> Result<Option<Json>, Fail> {
        self.engine(&[], |engine| {
            engine.look(|tx| last_used(tx, module, package))
        })
    }

    /// Whether a person knows what the model of a binding does with this
    /// program. A model is another one as soon as its address, its revision or
    /// how it is asked differs.
    pub(crate) fn standing(&self, package: &Package, binding: &Json) -> Result<Standing, Fail> {
        let module = package.program.module.as_str();
        self.standing_of(module, package.package_digest.as_str(), &asked_of(binding))
    }

    /// The same for what [`asked_of`] gives. A changed model is known when a
    /// person has read every kept month as this version does it with that model.
    pub(crate) fn standing_of(
        &self,
        module: &str,
        package: &str,
        asked: &Json,
    ) -> Result<Standing, Fail> {
        if !is_real(asked) {
            return Ok(Standing::Known);
        }
        let months = self.home.months(Some(module))?;
        let known: Vec<Option<&Sample>> = months.iter().map(Month::known).collect();
        let is_done = |one: &Option<&Sample>| {
            one.is_some_and(|one| one.model == *asked && one.package == package)
        };
        if !known.is_empty() && known.iter().all(is_done) {
            return Ok(Standing::Known);
        }
        let is_changed = match self.used(module, package)? {
            Some(used) => used != *asked,
            None => known.iter().flatten().any(|one| one.model != *asked),
        };
        Ok(match (is_changed, months.is_empty()) {
            (false, _) => Standing::Known,
            (true, true) => Standing::NoMonth,
            (true, false) => Standing::Unseen,
        })
    }

    /// Notes that a person has read what a changed model does differently. No
    /// approval of this model that is there now lets a run write, whatever
    /// binding or version of the program it is for.
    pub(crate) fn has_read(&self, module: &str, asked: &Json) -> Result<(), Fail> {
        let packages = self.home.packages(module)?;
        let all = self.engine(&[], |engine| {
            engine.look(|tx| {
                let mut all = Vec::new();
                for package in &packages {
                    for id in tx.approvals(package)? {
                        let envelope = tx.envelope(&id)?;
                        let of = text(get(&envelope, "record"), "binding").to_owned();
                        let of = tx.binding(&of)?;
                        if of.is_none_or(|of| asked_of(&of) == *asked) {
                            all.push(id);
                        }
                    }
                }
                Ok(all)
            })
        })?;
        self.home.save_signed(module, asked, &all)
    }

    /// Refuses to write with a changed model before a person saw what it does
    /// differently and signed for this mode after that.
    pub(crate) fn may_write(
        &self,
        package: &Package,
        binding: &Json,
        mode: &str,
    ) -> Result<(), Fail> {
        match self.standing(package, binding)? {
            Standing::Known => {}
            Standing::NoMonth => return Err(Fail::named("sample_missing")),
            Standing::Unseen => return Err(Fail::named("retest_needed")),
        }
        let module = package.program.module.as_str();
        let Some(before) = self.home.signed(module, &asked_of(binding))? else {
            return Ok(());
        };
        let newest = self.approval(package, binding, mode)?;
        if newest.is_some_and(|newest| before.contains(&newest)) {
            return Err(Fail::named("sign_again"));
        }
        Ok(())
    }

    /// The approval that a run rests on: the newest one that covers its mode and
    /// whose key a member of this computer has.
    fn approval(
        &self,
        package: &Package,
        binding: &Json,
        mode: &str,
    ) -> Result<Option<String>, Fail> {
        let binding = mandate_ledger::digest(binding);
        let package = package.package_digest.as_str();
        let members = self.home.members()?;
        self.engine(&[], |engine| {
            engine.look(|tx| {
                for id in tx.approvals(package)? {
                    let envelope = tx.envelope(&id)?;
                    let record = get(&envelope, "record");
                    let approved = text(get(record, "terms"), "mode");
                    let key = text(record, "key");
                    if text(record, "binding") == binding
                        && (approved == mode || approved == "live")
                        && members.iter().any(|member| text(member, "key") == key)
                    {
                        return Ok(Some(id));
                    }
                }
                Ok(None)
            })
        })
    }

    /// Refuses a signature that would come too early. A model outside needs one
    /// before the months can be done again with it, for the mode `supervised`
    /// alone, and that one lets nothing be written.
    pub(crate) fn may_sign(
        &self,
        package: &Package,
        binding: &Json,
        mode: &str,
    ) -> Result<Standing, Fail> {
        let standing = self.standing(package, binding)?;
        let is_to_try = mode == "supervised" && models(binding).into_iter().any(goes_out);
        match standing {
            Standing::NoMonth => Err(Fail::named("sample_missing")),
            Standing::Unseen if !is_to_try => Err(Fail::named("retest_needed")),
            standing => Ok(standing),
        }
    }
}

/// The copies that a run took of its inputs, by the names of the program, from
/// what its manifest says.
pub(crate) fn taken(manifest: &Json) -> BTreeMap<String, Json> {
    let paths = crate::json::members(get(manifest, "paths"));
    paths
        .filter_map(|(name, path)| {
            let taken = Json::read(crate::json::as_text(path)?.as_bytes()).ok()?;
            matches!(get(&taken, "files"), Json::List(_)).then(|| (name.to_owned(), taken))
        })
        .collect()
}

/// The files of the inputs, with the digests that the run took.
pub(crate) fn kept_of(taken: &BTreeMap<String, Json>) -> Vec<Kept> {
    let of = |(input, one): (&String, &Json)| {
        let files = list(one, "files").iter();
        let files = files.map(|file| Kept {
            input: input.clone(),
            name: text(file, "name").to_owned(),
            sha256: text(file, "digest").replace("sha256:", ""),
        });
        files.collect::<Vec<_>>()
    };
    taken.iter().flat_map(of).collect()
}
