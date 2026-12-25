use std::path::Path;

use mandate_runtime::Json;

use crate::mcp::{Desk, Refused, Start, Test};
use crate::program::{load, locked};
use crate::say::Fail;
use crate::session::{Order, Paths, Session, read_answers};

/// This computer as a model may use it.
pub(crate) struct Here(Session);

impl Here {
    pub(crate) fn open() -> Result<Here, Fail> {
        Session::open().map(Here)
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
        let answers = test.answers.as_ref().map(|path| read_answers(path));
        let order = Order {
            package: &package,
            mode: "test",
            input: &test.parameters,
            paths: test.samples.clone(),
            answers: answers.transpose()?,
        };
        Ok(self.0.start(&order)?.json())
    }

    fn start(&mut self, start: &Start) -> Result<Json, Refused> {
        let package = load(&start.file)?.package()?;
        let order = Order {
            package: &package,
            mode: &start.mode,
            input: &start.parameters,
            paths: Paths::new(),
            answers: None,
        };
        Ok(self.0.start(&order)?.json())
    }

    fn status(&mut self, run: &str) -> Result<Json, Refused> {
        Ok(self.0.seen(run)?.json())
    }

    fn runs(&mut self) -> Result<Json, Refused> {
        let (runs, _) = self.0.all()?;
        Ok(Json::List(runs.iter().map(|seen| seen.json()).collect()))
    }
}
