//! Gathers the entries of What's new (`src/news/`, one file each, and a folder for each version) into the program:
//! `news.rs` lists each entry's version folder, its file's name without `.json`, which is the entry's id, and its text;
//! `news_releases.rs` lists each version's folder and its `release.json`. No list of the files is kept in the source,
//! because every change that adds an entry would touch it. The entries are read, put in order and checked in
//! `engine/news.rs`.
//!
//! And the page's built files (`web/ui.js` and those beside it), which git ignores: the program carries them. A release
//! build stops when they are missing or older than their source, since nobody would see it before a person opens the
//! page. A debug build goes on, with a page that says it is not built when there is none, so work on Rust alone needs
//! no Node.js.

#[path = "src/news_files.rs"]
mod news_files;
#[path = "src/page_files.rs"]
mod page_files;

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
    page(Path::new(&out));
}

/// What to do about a page that is not there or out of date.
const BUILD_IT: &str = "Run scripts/build_page.sh, then build again";
/// In the page's place in a debug build when it is not built. The markup is index.html's.
const NOT_BUILT: &str = "document.getElementById(\"app\").textContent = \"This Workroom was built without its page. Run scripts/build_page.sh, then build it again.\";\n";

/// Puts the page's files into `out`, and in `page_built.rs` whether they are the real ones.
fn page(out: &Path) {
    println!("cargo::rerun-if-changed=src/page_files.rs");
    println!("cargo::rerun-if-env-changed=WORKROOM_PAGE_APART");
    let release = env::var("PROFILE").is_ok_and(|p| p == "release");
    // The quick check's builds (scripts/quick_check.py): there the program reads the page from its folder.
    if !release && env::var_os("WORKROOM_PAGE_APART").is_some() {
        return put(out, false);
    }
    // The folder, not its files: a file that is not there would have cargo run this at every build.
    println!("cargo::rerun-if-changed=web");
    if release {
        // Not in a debug build: each edit of the page's source would build the program again. What is in web-app one by
        // one, as cargo would look through all packages in the whole folder: so a new file right in it is seen at the
        // next build this runs for, not at once. scripts/build_page.sh sees it always.
        for entry in fs::read_dir("web-app").expect("web-app is there") {
            let name = entry.expect("web-app can be read").file_name();
            if name != "node_modules" {
                println!("cargo::rerun-if-changed=web-app/{}", name.display());
            }
        }
    }
    let wrong = match page_files::look(Path::new(".")).unwrap_or_else(|e| panic!("{e}")) {
        page_files::Page::Fresh => None,
        page_files::Page::Missing(file) => Some((
            false,
            format!("the page is not built (web/{file} is missing)"),
        )),
        page_files::Page::Older(file) => Some((
            true,
            format!("the built page is not what its source makes ({file} changed)"),
        )),
    };
    if let Some((_, why)) = &wrong {
        if release {
            // The words alone, without a panic's place in this file.
            eprintln!("{why}. {BUILD_IT}.");
            std::process::exit(1);
        }
        println!("cargo::warning={why}. {BUILD_IT}.");
    }
    put(out, wrong.is_none_or(|(there, _)| there));
}

/// The page's files as built, or what stands in for them.
fn put(out: &Path, built: bool) {
    for file in page_files::BUILT {
        let text = if built {
            fs::read_to_string(Path::new("web").join(file))
                .unwrap_or_else(|e| panic!("web/{file}: {e}"))
        } else if file == "ui.js" {
            NOT_BUILT.to_string()
        } else {
            String::new()
        };
        fs::write(out.join(file), text).expect("the page can be written");
    }
    fs::write(out.join("page_built.rs"), format!("{built}")).expect("the word can be written");
}
