//! Small helpers that most of Workroom uses and that know nothing of what it does: how names are made (`names`), where
//! things are (`paths`), lists and long texts in a sentence (`words`), and files written whole or not at all (`fsutil`).
//!
//! A helper belongs here when two crates need it. One that only the program uses stays with the program.

pub mod fsutil;
pub mod names;
pub mod paths;
pub mod words;
