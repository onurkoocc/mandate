//! The comparison of a month that people finished with what a program plans
//! to write.
//!
//! [`compare`] takes the finished table (the key), the planned file and a
//! [`Map`], which says where both name their units, sets, reasons and values.
//! It opens no file: the caller reads the key only after the run has ended,
//! so that no run can see it. [`changes`] sets the results of two models side
//! by side, and a [`Sample`] is what is kept to do the month again.

mod changes;
mod compare;
mod composed;
mod fault;
mod fields;
mod map;
mod sample;
mod side;

pub use changes::{Aspect, Change, Changes, changes};
pub use compare::{Comparison, Difference, Kind, Numbers, Uncompared, UpperLimit, compare};
pub use fault::RehearseFault;
pub use map::Map;
pub use sample::{Kept, Sample};
pub use side::{File, Unit};
