//! The finished months that are kept to do them again, and what has to happen
//! with them before a program writes with another model.

use std::collections::BTreeMap;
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
    /// Whether an input is a folder.
    pub(crate) folders: BTreeMap<String, bool>,
    /// The digest of the map that a person read.
    pub(crate) map: String,
    /// The approvals that were there when a person saw what another model does
    /// differently. None of them lets a run write with it.
    pub(crate) signed: Option<Vec<String>>,
}

/// One month. Its files lie in its folder: `inputs`, and in `current` what a
/// person has seen and in `next` what they have not.
#[derive(Clone, Debug)]
pub(crate) struct Month {
    pub(crate) id: String,
    pub(crate) folder: PathBuf,
    pub(crate) about: About,
    pub(crate) current: Option<Sample>,
    pub(crate) next: Option<Sample>,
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

/// The names of the models in what [`asked_of`] gives.
pub(crate) fn model_names(asked: &Json) -> String {
    let whole = if get(asked, "models_by_step") == &NULL {
        object([("model", asked.clone())])
    } else {
        asked.clone()
    };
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
            folders: crate::json::members(get(json, "folders"))
                .map(|(name, one)| (name.to_owned(), one == &Json::Bool(true)))
                .collect(),
            map: text(json, "map").to_owned(),
            signed: match get(json, "signed") {
                Json::List(all) => Some(
                    all.iter()
                        .filter_map(crate::json::as_text)
                        .map(str::to_owned)
                        .collect(),
                ),
                _ => None,
            },
        }
    }

    fn json(&self) -> Json {
        let folders = self.folders.iter();
        let folders = folders.map(|(name, is)| (name.clone(), Json::Bool(*is)));
        let signed = self.signed.as_ref();
        object([
            ("folders", Json::Object(folders.collect())),
            ("input", self.input.clone()),
            ("map", word(&self.map)),
            ("module", word(&self.module)),
            ("output", word(&self.output)),
            (
                "signed",
                signed.map_or(NULL, |all| Json::List(all.iter().map(word).collect())),
            ),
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
        })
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

    /// Keeps a sample that no person has seen.
    pub(crate) fn keep_next(
        &mut self,
        sample: Sample,
        map: &[u8],
        key: &[u8],
        result: &[u8],
    ) -> Result<(), Fail> {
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
/// program of this name.
fn last_used(tx: &mut Tx<'_>, module: &str) -> Result<Option<Json>, mandate_ledger::Error> {
    let mut last: Option<(String, Json)> = None;
    let mut names: BTreeMap<String, bool> = BTreeMap::new();
    for info in tx.runs(None)? {
        let accepted = tx.run(&info.run)?.accepted().clone();
        if !matches!(text(&accepted, "mode"), "supervised" | "live") {
            continue;
        }
        let package = text(&accepted, "package").to_owned();
        let is_it = match names.get(&package) {
            Some(is_it) => *is_it,
            None => {
                let (_, program) = tx.package(&package)?;
                let is_it = text(&program, "module") == module;
                names.insert(package, is_it);
                is_it
            }
        };
        let binding = tx.binding(text(&accepted, "binding"))?;
        let Some(binding) = binding.filter(|binding| is_it && is_live(binding)) else {
            continue;
        };
        let events = tx.events(&info.run, 0)?;
        let at = events.first().map_or("", |(event, _)| text(event, "at"));
        if last
            .as_ref()
            .is_none_or(|(before, _)| before.as_str() <= at)
        {
            last = Some((at.to_owned(), asked_of(&binding)));
        }
    }
    Ok(last.map(|(_, asked)| asked))
}

impl Session {
    /// Whether a person knows what the model of a binding does with this
    /// program. A model is another one as soon as its address, its revision or
    /// how it is asked differs.
    pub(crate) fn standing(&self, package: &Package, binding: &Json) -> Result<Standing, Fail> {
        if !is_live(binding) {
            return Ok(Standing::Known);
        }
        let module = package.program.module.as_str();
        let asked = asked_of(binding);
        let months = self.home.months(Some(module))?;
        let mut seen = months.iter().filter_map(|month| month.current.as_ref());
        if seen.clone().any(|sample| sample.model != asked) {
            return Ok(Standing::Unseen);
        }
        if seen.any(|sample| sample.model == asked) {
            return Ok(Standing::Known);
        }
        let used = self.engine(&[], |engine| engine.look(|tx| last_used(tx, module)))?;
        Ok(match used {
            Some(used) if used != asked && months.is_empty() => Standing::NoMonth,
            Some(used) if used != asked => Standing::Unseen,
            _ => Standing::Known,
        })
    }

    /// Refuses to write with a changed model before a person saw what it does
    /// differently and signed after that.
    pub(crate) fn may_write(&self, package: &Package, binding: &Json) -> Result<(), Fail> {
        match self.standing(package, binding)? {
            Standing::Known => {}
            Standing::NoMonth => return Err(Fail::named("sample_missing")),
            Standing::Unseen => return Err(Fail::named("retest_needed")),
        }
        if !is_live(binding) {
            return Ok(());
        }
        let months = self.home.months(Some(&package.program.module))?;
        let before: Vec<&Vec<String>> = months
            .iter()
            .filter_map(|month| month.about.signed.as_ref())
            .collect();
        if before.is_empty() {
            return Ok(());
        }
        let all = self.approvals(package, binding)?;
        let is_after = |id: &String| before.iter().all(|before| !before.contains(id));
        if all.is_empty() || all.iter().any(is_after) {
            return Ok(());
        }
        Err(Fail::named("sign_again"))
    }

    /// The approvals of a program with a binding.
    pub(crate) fn approvals(&self, package: &Package, binding: &Json) -> Result<Vec<String>, Fail> {
        let binding = mandate_ledger::digest(binding);
        let package = package.package_digest.as_str();
        self.engine(&[], |engine| {
            engine.look(|tx| {
                let mut out = Vec::new();
                for id in tx.approvals(package)? {
                    let envelope = tx.envelope(&id)?;
                    if text(get(&envelope, "record"), "binding") == binding {
                        out.push(id);
                    }
                }
                Ok(out)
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
