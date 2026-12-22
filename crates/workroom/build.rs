//! Gathers the entries of What's new (`src/news/*.json`, one file each) into the program: a list of each file's name
//! without `.json`, which is the entry's id, and its text. No list of the files is kept in the source, because every
//! change that adds an entry would touch it. The entries are read, put in order and checked in `engine/news.rs`.

use std::path::Path;
use std::{env, fs};

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    // The whole folder: an entry added, changed or taken away.
    println!("cargo::rerun-if-changed=src/news");
    let mut found: Vec<(String, String)> = fs::read_dir("src/news")
        .expect("src/news is there")
        .map(|e| e.expect("src/news can be listed").path())
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .map(|p| {
            let id = p.file_stem().and_then(|s| s.to_str());
            let id = id.unwrap_or_else(|| panic!("{} is not UTF-8", p.display()));
            let text = fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
            (id.to_string(), text)
        })
        .collect();
    // A folder is listed in no set order; the same source makes the same program.
    found.sort();
    // The texts themselves, not include_str! of their paths: a kept target/ may be used from another folder.
    let out = env::var_os("OUT_DIR").expect("cargo sets OUT_DIR");
    fs::write(Path::new(&out).join("news.rs"), format!("&{found:?}"))
        .expect("the list can be written");
}
