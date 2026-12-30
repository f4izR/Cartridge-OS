//! Finding installed games. `parsers` and `names` are pure text-in, data-out; everything that touches the
//! disk or the registry sits in the scanners around them.

pub mod executables;
pub mod names;
pub mod parsers;
mod sources;
pub mod standalone;

pub use sources::*;
