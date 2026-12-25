use crate::FileFault;

/// How much one reading may take. A file that needs more is refused as
/// `too_large`, before the memory is taken.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// The bytes of one file.
    pub file: usize,
    /// The bytes that all packed parts of one file may unpack to.
    pub unpacked: usize,
    /// The parts of one packed file.
    pub parts: usize,
    /// The rows of one sheet.
    pub rows: usize,
    /// The cells of one sheet.
    pub cells: usize,
    /// How deep elements or objects may stand inside each other.
    pub depth: usize,
    /// The pages of one document.
    pub pages: usize,
    /// The drawing steps of one document.
    pub steps: usize,
}

impl Limits {
    /// Refuses a list of a file, such as its styles, that is longer than a
    /// sheet may have cells.
    pub(crate) fn list(&self, length: usize, what: &str) -> Result<(), FileFault> {
        if length > self.cells {
            return Err(FileFault::too_large(format!("{length} {what}")));
        }
        Ok(())
    }
}

impl Default for Limits {
    fn default() -> Limits {
        Limits {
            file: 64 << 20,
            unpacked: 256 << 20,
            parts: 10_000,
            rows: 1_048_576,
            cells: 5_000_000,
            depth: 64,
            pages: 2_000,
            steps: 5_000_000,
        }
    }
}
