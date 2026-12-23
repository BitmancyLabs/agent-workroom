//! What a task's run gets from a ready-made build that saw files the task does not have, with the real Cargo: only what
//! the files that are there now give. Each test builds a small package at one place, as Workroom's runs do, then lays out
//! the task's files there and builds again beside what was kept.

use super::*;

/// The time of every file a commit is laid out with, long before any build.
const OLD: Time = (1_700_000_000, 0);

struct Place {
    dir: testdir::TestDir,
    /// The files both have, but for the one that a test takes away.
    files: BTreeMap<&'static str, String>,
}

impl Place {
    /// A package of one library, with a second one beside it that does not use it.
    fn new(name: &str) -> Place {
        let dir = testdir::TestDir::new("workroom-ready-cargo", name);
        let text = |t: &str| t.to_string();
        let files = BTreeMap::from([
            (
                "Cargo.toml",
                text("[workspace]\nmembers = [\"own\", \"other\"]\nresolver = \"2\"\n"),
            ),
            (
                "own/Cargo.toml",
                text("[package]\nname = \"own\"\nversion = \"0.1.0\"\nedition = \"2021\"\n"),
            ),
            ("own/src/lib.rs", text("pub mod part;\n")),
            ("own/src/part.rs", text("")),
            ("own/tests/one.rs", text("#[test]\nfn one() {}\n")),
            (
                "other/Cargo.toml",
                text("[package]\nname = \"other\"\nversion = \"0.1.0\"\nedition = \"2021\"\n"),
            ),
            ("other/src/lib.rs", text("")),
            ("Makefile", text("all:\n")),
        ]);
        Place { dir, files }
    }

    fn work(&self) -> PathBuf {
        self.dir.path().join("work")
    }

    fn kept(&self) -> PathBuf {
        self.dir.path().join("kept")
    }

    /// Lay the files out as new ones, with the time of the laying out where a task does it.
    fn lay_out(&self, time: Option<Time>) {
        check::remove_tree(&self.work());
        for (name, text) in &self.files {
            let at = self.work().join(name);
            std::fs::create_dir_all(at.parent().unwrap()).unwrap();
            std::fs::write(&at, text).unwrap();
            if let Some(time) = time {
                set_time(&at, time).unwrap();
            }
        }
    }

    /// What `cargo test` says of the work, and whether it ended well.
    fn cargo(&self) -> (bool, String) {
        // The one that runs these tests; the one that built them where they are started by themselves.
        let cargo = std::env::var_os("CARGO").unwrap_or_else(|| env!("CARGO").into());
        let out = Command::new(cargo)
            .args([
                "test",
                "--offline",
                "--workspace",
                "--no-fail-fast",
                "--",
                "--nocapture",
            ])
            .current_dir(self.work())
            .env("CARGO_TARGET_DIR", self.work().join("target"))
            .env("CARGO_TERM_COLOR", "never")
            .env_remove("RUSTFLAGS")
            .env_remove("RUSTC_WRAPPER")
            .output()
            .unwrap();
        let said = [out.stdout, out.stderr].concat();
        (
            out.status.success(),
            String::from_utf8_lossy(&said).into_owned(),
        )
    }

    /// Build a commit of these files, and keep the build with its list as a task's copy has it.
    fn build(&self) {
        self.lay_out(Some(OLD));
        let mut kept = Kept::at(self.kept(), None);
        std::fs::create_dir_all(self.kept()).unwrap();
        let fit = kept.settle((&self.work(), &self.work()), &self.kept(), Ok(Vec::new()));
        assert!(matches!(fit, Fit::Not(_)), "nothing was there before");
        let (good, said) = self.cargo();
        assert!(good, "{said}");
        std::fs::rename(self.work().join("target"), self.kept().join("target")).unwrap();
        kept.look_again(&self.work());
        kept.ended();
        let files = files_for_a_copy(&self.kept()).unwrap();
        std::fs::write(list_of(&self.kept()), files.text()).unwrap();
    }

    /// The task's first run, with the files as they are now: how the build fits, and what Cargo then says.
    fn run(&self) -> (Fit, bool, String) {
        self.lay_out(Some((OLD.0 + 1000, 0)));
        let mut kept = Kept::at(self.kept(), Some((OLD.0 + 2000, 0)));
        let ignored = Ok(vec!["target/".to_string()]);
        let fit = kept.settle((&self.work(), &self.work()), &self.kept(), ignored);
        if let Fit::OnlyCargos(_) = fit {
            cargos::keep_only(&self.kept(), self.work().to_str().unwrap()).unwrap();
        }
        std::fs::rename(self.kept().join("target"), self.work().join("target")).unwrap();
        let (good, said) = self.cargo();
        (fit, good, said)
    }
}

fn gone(fit: &Fit, name: &str) -> bool {
    matches!(fit, Fit::OnlyCargos(why) if why.contains(name))
}

#[test]
fn a_test_that_is_gone_is_not_run_and_what_comes_from_elsewhere_is_not_built_again() {
    let mut p = Place::new("test");
    for (name, text) in [
        (
            "Cargo.toml",
            "[package]\nname = \"elsewhere\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
        ),
        ("src/lib.rs", ""),
    ] {
        let at = p.dir.path().join("elsewhere").join(name);
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::fs::write(at, text).unwrap();
    }
    let toml = p.files.get_mut("own/Cargo.toml").unwrap();
    toml.push_str("[dependencies]\nelsewhere = { path = \"../../elsewhere\" }\n");
    p.files
        .insert("own/tests/two.rs", "#[test]\nfn two() {}\n".into());
    p.build();
    p.files.remove("own/tests/two.rs");
    let (fit, good, said) = p.run();
    assert!(gone(&fit, "own/tests/two.rs"), "{fit:?}");
    assert!(good && said.contains("test one ... ok"), "{said}");
    assert!(!said.contains("test two"), "{said}");
    assert!(said.contains("Compiling own "), "{said}");
    assert!(!said.contains("Compiling elsewhere "), "{said}");
}

/// Cargo is told nothing of what a macro reads. So where a file is gone all of the project's packages are built again,
/// also those that lost none.
#[test]
fn a_macro_that_reads_a_folder_sees_that_a_file_is_gone() {
    let mut p = Place::new("macro");
    p.files.insert(
        "other/Cargo.toml",
        "[package]\nname = \"other\"\nversion = \"0.1.0\"\nedition = \"2021\"\n[lib]\nproc-macro = true\n".into(),
    );
    p.files.insert(
        "other/src/lib.rs",
        "#[proc_macro]\npub fn texts(_: proc_macro::TokenStream) -> proc_macro::TokenStream {\n\
         let at = std::env::var(\"CARGO_MANIFEST_DIR\").unwrap() + \"/../texts\";\n\
         std::fs::read_dir(at).unwrap().count().to_string().parse().unwrap()\n}\n"
            .into(),
    );
    let toml = p.files.get_mut("own/Cargo.toml").unwrap();
    toml.push_str("[dependencies]\nother = { path = \"../other\" }\n");
    p.files.insert(
        "own/tests/one.rs",
        "#[test]\nfn one() {\nprintln!(\"TEXTS {}\", other::texts!());\n}\n".into(),
    );
    p.files.insert("texts/a.txt", "a".into());
    p.files.insert("texts/b.txt", "b".into());
    p.build();
    p.files.remove("texts/b.txt");
    let (fit, good, said) = p.run();
    assert!(gone(&fit, "texts/b.txt"), "{fit:?}");
    assert!(good && said.contains("TEXTS 1"), "{said}");
}

#[test]
fn a_part_or_a_text_that_is_gone_fails_the_build() {
    for (n, name) in ["own/src/part.rs", "own/text.txt"].into_iter().enumerate() {
        let mut p = Place::new(&format!("part{n}"));
        p.files.insert("own/text.txt", "x".into());
        p.files.insert(
            "own/src/lib.rs",
            "pub mod part;\npub const TEXT: &str = include_str!(\"../text.txt\");\n".into(),
        );
        p.build();
        p.files.remove(name);
        let (fit, good, said) = p.run();
        assert!(gone(&fit, name), "{fit:?}");
        assert!(!good, "{name}: {said}");
    }
}

/// The gap in Cargo's own notes: with nothing said of what a build script reads, it goes by the latest time of the
/// package's files, which a file that goes seldom changes.
#[test]
fn a_build_script_runs_again_when_a_file_of_its_package_is_gone_whatever_it_says_of_itself() {
    for (n, says) in [
        "",
        "println!(\"cargo::rerun-if-changed=build.rs\");",
        "println!(\"cargo::rerun-if-changed=texts\");",
    ]
    .into_iter()
    .enumerate()
    {
        let mut p = Place::new(&format!("script{n}"));
        p.files.insert(
            "own/build.rs",
            format!(
                "use std::{{env, fs}};\nfn main() {{\n{says}\nlet out = env::var(\"OUT_DIR\").unwrap();\n\
                 for e in fs::read_dir(\"texts\").unwrap() {{\nlet e = e.unwrap();\n\
                 fs::copy(e.path(), format!(\"{{out}}/{{}}\", e.file_name().to_str().unwrap())).unwrap();\n}}\n}}\n"
            ),
        );
        p.files.insert("own/texts/a.txt", "a".into());
        p.files.insert("own/texts/b.txt", "b".into());
        p.files.insert(
            "own/tests/one.rs",
            "#[test]\nfn one() {\nlet mut n: Vec<_> = std::fs::read_dir(env!(\"OUT_DIR\")).unwrap()\
             .map(|e| e.unwrap().file_name().into_string().unwrap()).collect();\nn.sort();\n\
             println!(\"MADE {n:?}\");\n}\n"
                .into(),
        );
        p.build();
        p.files.remove("own/texts/b.txt");
        let (fit, good, said) = p.run();
        assert!(gone(&fit, "own/texts/b.txt"), "{fit:?}");
        assert!(good && said.contains("MADE [\"a.txt\"]"), "{says}: {said}");
    }
}

#[test]
fn a_program_whose_source_is_gone_is_not_there_to_be_started() {
    let mut p = Place::new("program");
    for name in ["own/src/bin/stays.rs", "own/src/bin/goes.rs"] {
        p.files.insert(name, "fn main() {}\n".into());
    }
    p.files.insert(
        "other/tests/starts.rs",
        "#[test]\nfn starts() {\nlet at = concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/../target/debug/\");\n\
         for n in [\"stays\", \"goes\"] {\n\
         println!(\"{n} {}\", std::process::Command::new(format!(\"{at}{n}\")).status().is_ok());\n}\n}\n"
            .into(),
    );
    p.build();
    p.files.remove("own/src/bin/goes.rs");
    let (fit, good, said) = p.run();
    assert!(gone(&fit, "own/src/bin/goes.rs"), "{fit:?}");
    assert!(good && said.contains("stays true"), "{said}");
    assert!(said.contains("goes false"), "{said}");
}

#[test]
fn another_makefile_takes_away_what_make_built_and_nothing_of_cargos() {
    let mut p = Place::new("makefile");
    p.build();
    std::fs::create_dir_all(p.kept().join("target/by-make")).unwrap();
    std::fs::write(p.kept().join("target/by-make/x"), "x").unwrap();
    std::fs::create_dir_all(p.kept().join("dist")).unwrap();
    p.files.insert("Makefile", "all: other\n".into());
    let (fit, good, said) = p.run();
    assert!(gone(&fit, "Makefile"), "{fit:?}");
    assert!(good && !said.contains("Compiling"), "{said}");
    assert!(!p.kept().join("dist").exists() && !p.work().join("target/by-make").exists());
}

#[test]
fn a_changed_file_is_built_and_one_that_is_as_it_was_is_not() {
    let mut p = Place::new("changed");
    p.build();
    p.files
        .insert("other/src/lib.rs", "pub fn new() {}\n".into());
    let (fit, good, said) = p.run();
    assert_eq!(fit, Fit::Whole);
    assert!(good && said.contains("Compiling other "), "{said}");
    assert!(!said.contains("Compiling own "), "{said}");
}
