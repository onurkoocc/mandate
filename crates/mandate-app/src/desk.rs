use std::path::Path;

use mandate_engine::Adapters as _;
use mandate_lang::lock::Package;
use mandate_runtime::Json;

use crate::json::list;
use crate::mcp::{Desk, Refused, Start, Test};
use crate::program::{load, locked};
use crate::say::Fail;
use crate::session::{Order, Paths, Session, read_answers};
use crate::target::is_live;

/// Reasons that name a sample file, which the model gave itself.
const ABOUT_SAMPLES: [&str; 10] = [
    "device",
    "input_changed",
    "input_count",
    "input_in_use",
    "input_name",
    "input_size",
    "link",
    "missing_input",
    "unreadable",
    "wrong_input",
];

/// This computer as a model may use it.
pub(crate) struct Here(Session);

impl Here {
    pub(crate) fn open() -> Result<Here, Fail> {
        let session = Session::open()?;
        session.local.close();
        Ok(Here(session))
    }

    /// Refuses a program whose binding names a live model.
    fn no_model(&self, package: &Package) -> Result<(), Refused> {
        let bound = self.0.home.bound(package.package_digest.as_str())?;
        if bound.is_some_and(|bound| is_live(&bound.binding)) {
            return Err(Fail::named("model_outside").bare());
        }
        Ok(())
    }
}

impl Desk for Here {
    fn lock(&mut self, program: &str, previous: Option<&Path>) -> Result<String, Refused> {
        let previous = match previous {
            Some(path) => {
                let source = load(path)?;
                source.is_locked().then(|| source.package()).transpose()?
            }
            None => None,
        };
        Ok(locked(
            &self.0.home,
            &self.0.local,
            program,
            previous.as_ref(),
        )?)
    }

    fn test(&mut self, test: &Test) -> Result<Json, Refused> {
        let package = load(&test.file)?.package_here(&self.0.home, &self.0.local)?;
        let has = |manifest: &Json, name| !list(manifest, name).is_empty();
        let mut manifests = package.portable.adapters.keys();
        if manifests.any(|name| {
            let manifest = self.0.local.manifest(name).unwrap_or(Json::Null);
            has(&manifest, "secrets") || has(&manifest, "destinations")
        }) {
            return Err(Fail::named("adapter_outside").bare());
        }
        if test.answers.is_none() {
            self.no_model(&package)?;
        }
        let answers = test.answers.as_ref().map(|path| read_answers(path));
        let order = Order {
            package: &package,
            mode: "test",
            input: &test.parameters,
            paths: test.samples.clone(),
            answers: answers.transpose()?,
        };
        let done = self.0.start(&order).map_err(|fail| {
            if ABOUT_SAMPLES.contains(&fail.reason.as_str()) {
                Refused::new(&fail.reason, fail.message)
            } else {
                fail.bare()
            }
        });
        Ok(done?.json())
    }

    fn start(&mut self, start: &Start) -> Result<Json, Refused> {
        let package = load(&start.file)?.package()?;
        self.no_model(&package)?;
        let order = Order {
            package: &package,
            mode: &start.mode,
            input: &start.parameters,
            paths: Paths::new(),
            answers: None,
        };
        Ok(self.0.start(&order).map_err(Fail::bare)?.json())
    }

    fn status(&mut self, run: &str) -> Result<Json, Refused> {
        Ok(self.0.seen(run)?.json())
    }

    fn runs(&mut self) -> Result<Json, Refused> {
        let (runs, _) = self.0.all()?;
        Ok(Json::List(runs.iter().map(|seen| seen.json()).collect()))
    }
}
