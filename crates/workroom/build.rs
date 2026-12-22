//! Gathers the entries of What's new (`src/news/`, one file each, and a folder for each version) into the program:
//! `news.rs` lists each entry's version folder, its file's name without `.json`, which is the entry's id, and its text;
//! `news_releases.rs` lists each version's folder and its `release.json`. No list of the files is kept in the source,
//! because every change that adds an entry would touch it. The entries are read, put in order and checked in
//! `engine/news.rs`.

#[path = "src/news_files.rs"]
mod news_files;

use std::path::Path;
use std::{env, fs};

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed=src/news_files.rs");
    // The whole folder and what is in it: an entry added, changed, moved or taken away.
    println!("cargo::rerun-if-changed=src/news");
    let found = news_files::gather(Path::new("src/news")).unwrap_or_else(|e| panic!("{e}"));
    // The texts themselves, not include_str! of their paths: a kept target/ may be used from another folder.
    let out = env::var_os("OUT_DIR").expect("cargo sets OUT_DIR");
    let write = |name: &str, list: String| {
        fs::write(Path::new(&out).join(name), list).expect("the list can be written")
    };
    write("news.rs", format!("&{:?}", found.entries));
    write("news_releases.rs", format!("&{:?}", found.releases));
}
