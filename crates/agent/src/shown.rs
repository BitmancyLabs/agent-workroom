//! What of an agent program's own install may be shown in the sandbox. Hermes and Pi are installed as folders, and an
//! install can lie anywhere: in the home folder, beside sign-ins, over a file with keys. So each folder is
//! held against the same rules here ([`folder_problem`]), when the install is found and again before every turn. A
//! rule that only one program needs stays with it and is handed in. What is shown by its single file (Pi's runtime,
//! and what of an install lies in `/usr/local/bin`) is only kept out of the private places ([`file_problem`]).

use std::path::{Path, PathBuf};

/// Files that hold an agent program's or a provider's keys and sign-ins. No folder that holds one of them, by that
/// name, anywhere in it, is shown.
const PRIVATE_FILES: [&str; 2] = [".env", "auth.json"];

/// How deep, and through how many entries, a folder that would be shown is looked through for [`PRIVATE_FILES`]. A
/// folder deeper or larger than that is refused: what was not looked at is not shown. A real install (its code, its
/// environment and its Python) is a few tens of thousands of entries.
pub(crate) const MAX_LOOK_DEPTH: usize = 40;
const MAX_LOOK_ENTRIES: usize = 300_000;

/// Why `folder` may not be shown to the agent, or `None`. `private` is every place the rules on tool folders keep out
/// (`entry/`): the well-known private folders of the home folder, Workroom's data folder, and every sign-in. The home
/// folder itself, or a folder that holds it, is refused, and so is a folder that holds a `.env` or an `auth.json` at
/// any depth ([`private_file_in`]), but for one in the system's `/usr` by its name and by its real path.
///
/// The folder is held against the rules by the name it was given and by its real path. `own` is the rule of the
/// program whose install it is, asked about each of the two after the home folder and before the private places.
pub(crate) fn folder_problem(
    folder: &Path,
    home: &Path,
    private: &[PathBuf],
    own: impl Fn(&Path) -> Option<String>,
) -> Option<String> {
    let real = crate::entry::settled(folder);
    let home_real = crate::entry::settled(home);
    for f in [folder, &real] {
        if [home, &home_real].iter().any(|h| h.starts_with(f)) {
            return Some(format!("{} holds your whole home folder", folder.display()));
        }
        if let Some(why) = own(f).or_else(|| meets_private(f, folder, private)) {
            return Some(why);
        }
    }
    // The sandbox shows the system's `/usr` anyway. A name can start there and lead elsewhere (`/usr/../opt/a`, a link).
    if [folder, &real].iter().all(|f| f.starts_with("/usr")) {
        return None;
    }
    match private_file_in(folder) {
        Ok(None) => None,
        Ok(Some(file)) => Some(format!(
            "{} holds a file named {}, which can hold keys ({})",
            folder.display(),
            file.file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            file.display()
        )),
        Err(why) => Some(why),
    }
}

/// The read-only binds (source, destination: the same) that show an install's folders, and its `files` by themselves.
/// `/usr` or a folder that holds `/usr/local/bin` is left out: the sandbox shows it already, but for what it hides
/// there, and a second bind would bring that back. A file that lies there is one of the `files`.
pub(crate) fn binds<'a>(
    folders: &'a [PathBuf],
    files: impl IntoIterator<Item = PathBuf> + 'a,
) -> Vec<(String, String)> {
    let hidden = Path::new(crate::entry::UNSHOWN_SYSTEM_DIR);
    folders
        .iter()
        .filter(|f| !hidden.starts_with(f))
        .cloned()
        .chain(files)
        .map(|f| {
            let s = f.to_string_lossy().into_owned();
            (s.clone(), s)
        })
        .collect()
}

/// Why the file `file` may not be shown by itself, or `None`: neither its name nor its real path may lie in a private
/// place or be one of [`PRIVATE_FILES`].
pub(crate) fn file_problem(file: &Path, home: &Path, private: &[PathBuf]) -> Option<String> {
    let real = crate::entry::settled(file);
    for f in [file, &real] {
        if f == home {
            return Some(format!("{} is your home folder", file.display()));
        }
        if let Some(why) = meets_private(f, file, private) {
            return Some(why);
        }
        if PRIVATE_FILES.iter().any(|n| f.ends_with(n)) {
            return Some(format!(
                "{} is a file that can hold keys ({})",
                file.display(),
                f.display()
            ));
        }
    }
    None
}

/// Why the place `f` may not be shown because it lies in a private place or holds one, or `None`. It is spoken of as
/// `named`.
fn meets_private(f: &Path, named: &Path, private: &[PathBuf]) -> Option<String> {
    for p in private {
        let p_real = crate::entry::settled(p);
        if [p, &p_real]
            .iter()
            .any(|p| p.starts_with(f) || f.starts_with(p))
        {
            return Some(format!(
                "{} meets {}, which an agent is shown nothing of",
                named.display(),
                p.display()
            ));
        }
    }
    None
}

/// The first file named as one of [`PRIVATE_FILES`] anywhere in `folder` (whatever it is: a file, a link, a folder),
/// looked for without following links, down to [`MAX_LOOK_DEPTH`] and through at most [`MAX_LOOK_ENTRIES`]
/// entries; a folder past either, or one that cannot be read, is an error. The whole folder is shown, so the whole
/// folder is looked through.
fn private_file_in(folder: &Path) -> Result<Option<PathBuf>, String> {
    let mut seen = 0usize;
    let mut todo = vec![(folder.to_path_buf(), 0usize)];
    while let Some((dir, depth)) = todo.pop() {
        let entries = std::fs::read_dir(&dir).map_err(|e| {
            format!(
                "{} cannot be looked through for files that hold keys: {e}",
                dir.display()
            )
        })?;
        for entry in entries {
            let entry = entry.map_err(|e| {
                format!(
                    "{} cannot be looked through for files that hold keys: {e}",
                    dir.display()
                )
            })?;
            seen += 1;
            if seen > MAX_LOOK_ENTRIES {
                return Err(format!(
                    "{} holds more than {MAX_LOOK_ENTRIES} entries, more than Workroom looks through for files that \
                     hold keys",
                    folder.display()
                ));
            }
            let path = entry.path();
            if PRIVATE_FILES.iter().any(|n| entry.file_name() == *n) {
                return Ok(Some(path));
            }
            // A link is not followed: the sandbox shows the link, not what it leads to outside the folder.
            if is_folder(entry.file_type(), &path)? {
                if depth + 1 > MAX_LOOK_DEPTH {
                    return Err(format!(
                        "{} is more than {MAX_LOOK_DEPTH} folders deep, deeper than Workroom looks for files that \
                         hold keys",
                        folder.display()
                    ));
                }
                todo.push((path, depth + 1));
            }
        }
    }
    Ok(None)
}

/// Is an entry a folder to look through? One whose kind cannot be told is refused, not passed over: it may be a
/// folder, and the whole of what is shown is looked through.
fn is_folder(kind: std::io::Result<std::fs::FileType>, path: &Path) -> Result<bool, String> {
    kind.map(|t| t.is_dir()).map_err(|e| {
        format!(
            "{} cannot be looked through for files that hold keys: what it is cannot be told ({e})",
            path.display()
        )
    })
}

#[cfg(test)]
mod tests {
    use super::{file_problem, is_folder};
    use crate::{hermes, pi};
    use std::os::unix::fs::symlink;
    use std::path::{Path, PathBuf};

    /// What the check says of `folder` for Hermes and for Pi, whose home folder is `home`.
    fn asked(folder: &Path, home: &Path, private: &[PathBuf]) -> [Option<String>; 2] {
        [
            hermes::folder_problem(folder, home, &home.join(".hermes"), private),
            pi::folder_problem(folder, home, private),
        ]
    }

    #[test]
    fn a_folder_is_refused_for_every_agent_alike_and_in_the_same_words() {
        let dir = testdir::TestDir::new("workroom-shown", "alike");
        let base = std::fs::canonicalize(dir.path()).unwrap();
        let home = base.join("people/me");
        let made = |path: PathBuf| {
            std::fs::create_dir_all(&path).unwrap();
            path
        };
        let file = |path: PathBuf| {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, "K=v").unwrap();
            path
        };
        let link = |to: &Path, at: PathBuf| {
            std::fs::create_dir_all(at.parent().unwrap()).unwrap();
            symlink(to, &at).unwrap();
            at
        };
        let logins = made(home.join("logins"));
        // A private place that is itself reached by a link: both its names are kept out.
        let vault = made(base.join("disk/vault"));
        let vault_named = link(&vault, home.join("vault"));
        let private = [logins.clone(), vault_named.clone(), home.join("not-yet")];

        let whole_home = |f: &Path| Some(format!("{} holds your whole home folder", f.display()));
        let meets = |f: &Path, p: &Path| {
            Some(format!(
                "{} meets {}, which an agent is shown nothing of",
                f.display(),
                p.display()
            ))
        };
        let holds = |f: &Path, name: &str, at: &Path| {
            Some(format!(
                "{} holds a file named {name}, which can hold keys ({})",
                f.display(),
                at.display()
            ))
        };

        let plain = made(home.join("tools/agent"));
        file(plain.join("lib/env"));
        file(plain.join("lib/.env.example"));
        let keys = home.join("tools/keys");
        let key = file(keys.join("a/b/c/auth.json"));
        let dotenv = home.join("tools/dotenv");
        let dotenv_file = file(dotenv.join(".env"));
        let named_so = home.join("tools/named");
        let folder_named_so = made(named_so.join("x/.env"));
        let linked_key = home.join("tools/linked-key");
        let key_link = link(Path::new("/nowhere"), linked_key.join("auth.json"));
        let links_out = home.join("tools/links-out");
        link(&keys, links_out.join("elsewhere"));
        let to_home = link(&home, base.join("links/home"));
        let above_home = link(&base.join("people"), base.join("links/people"));
        let to_logins = link(&logins, home.join("tools/to-logins"));
        let into_logins = link(&made(logins.join("a")), home.join("tools/into-logins"));
        let to_plain = link(&plain, base.join("links/plain"));
        let to_keys = link(&keys, base.join("links/keys"));
        let above_logins = home.join("tools/above");
        let inner = made(above_logins.join("inner/logins"));
        // A name that starts in `/usr` and leads out of it is looked through like any other.
        let by_usr = Path::new("/usr/..").join(keys.strip_prefix("/").unwrap());
        // It holds a key file and meets a private place: the place is named.
        let both = made(logins.join("both"));
        file(both.join(".env"));

        let cases: Vec<(&Path, Option<String>)> = vec![
            (&plain, None),
            (&to_plain, None),
            // A link in a folder is shown as a link, not as what it leads to.
            (&links_out, None),
            // The system's own folder, which the sandbox shows anyway, is not looked through.
            // One that isn't there says so: looked through, it would be refused.
            (Path::new("/usr/lib"), None),
            (Path::new("/usr/lib/workroom-no-such-folder"), None),
            (&home, whole_home(&home)),
            (Path::new("/"), whole_home(Path::new("/"))),
            (&to_home, whole_home(&to_home)),
            (&above_home, whole_home(&above_home)),
            (&logins, meets(&logins, &logins)),
            (&to_logins, meets(&to_logins, &logins)),
            (&into_logins, meets(&into_logins, &logins)),
            (&vault, meets(&vault, &vault_named)),
            (&vault_named, meets(&vault_named, &vault_named)),
            (&both, meets(&both, &logins)),
            (&keys, holds(&keys, "auth.json", &key)),
            (
                &to_keys,
                holds(&to_keys, "auth.json", &to_keys.join("a/b/c/auth.json")),
            ),
            (
                &by_usr,
                holds(&by_usr, "auth.json", &by_usr.join("a/b/c/auth.json")),
            ),
            (&dotenv, holds(&dotenv, ".env", &dotenv_file)),
            (&named_so, holds(&named_so, ".env", &folder_named_so)),
            (&linked_key, holds(&linked_key, "auth.json", &key_link)),
        ];
        for (folder, said) in cases {
            for got in asked(folder, &home, &private) {
                assert_eq!(got, said, "{}", folder.display());
            }
        }

        // A folder above a private place, though it holds nothing but that.
        for got in asked(&above_logins, &home, std::slice::from_ref(&inner)) {
            assert_eq!(got, meets(&above_logins, &inner));
        }
        // Private places are looked at in the order they are given.
        let twice = [logins.join("both"), logins.clone()];
        for got in asked(&both, &home, &twice) {
            assert_eq!(got, meets(&both, &twice[0]));
        }
        // What cannot be looked through is refused, not passed over.
        let gone = home.join("tools/gone");
        for got in asked(&gone, &home, &private) {
            let said = got.unwrap();
            assert!(
                said.starts_with(&format!(
                    "{} cannot be looked through for files that hold keys: ",
                    gone.display()
                )),
                "{said}"
            );
        }
        // Deeper than is looked through: 40 folders are, 41 are not.
        let deep = home.join("tools/deep");
        let last = (0..40).fold(deep.clone(), |at, _| at.join("d"));
        made(last.clone());
        for got in asked(&deep, &home, &private) {
            assert_eq!(got, None);
        }
        made(last.join("d"));
        for got in asked(&deep, &home, &private) {
            assert_eq!(
                got,
                Some(format!(
                    "{} is more than 40 folders deep, deeper than Workroom looks for files that hold keys",
                    deep.display()
                ))
            );
        }
    }

    #[test]
    fn both_the_name_and_the_real_place_of_a_folder_count() {
        let dir = testdir::TestDir::new("workroom-shown", "names");
        let base = std::fs::canonicalize(dir.path()).unwrap();
        let (real_home, tools) = (base.join("disk/me"), base.join("tools/agent"));
        for f in [
            real_home.join("logins"),
            base.join("disk/hermes/profiles"),
            tools.clone(),
        ] {
            std::fs::create_dir_all(f).unwrap();
        }
        // A home folder that is a link: a folder above its real place holds it too.
        let home = base.join("me");
        symlink(&real_home, &home).unwrap();
        let disk = base.join("disk");
        for got in asked(&disk, &home, &[]) {
            assert_eq!(
                got,
                Some(format!("{} holds your whole home folder", disk.display()))
            );
        }
        // A link that lies in a private place, and leads out of it.
        let logins = home.join("logins");
        let out = logins.join("out");
        symlink(&tools, &out).unwrap();
        for got in asked(&out, &home, std::slice::from_ref(&logins)) {
            assert_eq!(
                got,
                Some(format!(
                    "{} meets {}, which an agent is shown nothing of",
                    out.display(),
                    logins.display()
                ))
            );
        }
        // Hermes' own folder that is a link: its real place is its own folder too.
        let data = home.join(".hermes");
        symlink(base.join("disk/hermes"), &data).unwrap();
        let profiles = base.join("disk/hermes/profiles");
        let said = hermes::folder_problem(&profiles, &home, &data, &[]).unwrap();
        assert!(said.contains("outside its install"), "{said}");
    }

    #[test]
    fn a_file_shown_by_itself_lies_in_no_private_place() {
        let dir = testdir::TestDir::new("workroom-shown", "file");
        let base = std::fs::canonicalize(dir.path()).unwrap();
        std::fs::create_dir_all(base.join("me/.ssh")).unwrap();
        for (to, at) in [("me/.ssh/bun", "me/bun"), ("me", "to-me")] {
            symlink(base.join(to), base.join(at)).unwrap();
        }
        std::fs::write(base.join("me/.ssh/bun"), "").unwrap();
        std::fs::write(base.join("node"), "").unwrap();
        std::fs::write(base.join("auth.json"), "").unwrap();
        symlink(base.join("node"), base.join("me/.ssh/out")).unwrap();
        symlink(base.join("auth.json"), base.join("keyed")).unwrap();
        let home = &base.join("me");
        let private = [home.join(".ssh")];
        let asked = |f: &Path| file_problem(f, home, &private);
        // By its name and by its real place: a link put there after the install was found leads the sandbox there.
        for (link, said) in [
            (home.join("bun"), "/me/bun meets "),
            (base.join("to-me"), "/to-me is your home folder"),
            (home.join(".ssh/out"), "/me/.ssh/out meets "),
            (
                base.join("auth.json"),
                "/auth.json is a file that can hold keys",
            ),
            (base.join("keyed"), "/keyed is a file that can hold keys"),
        ] {
            let got = asked(&link).unwrap_or_default();
            assert!(got.contains(said), "{got}");
        }
        assert_eq!(asked(&home.join(".bun/bin/bun")), None);
        assert_eq!(
            asked(home),
            Some(format!("{} is your home folder", home.display()))
        );
        assert_eq!(
            asked(&home.join(".ssh/bun")),
            Some(format!(
                "{0}/.ssh/bun meets {0}/.ssh, which an agent is shown nothing of",
                home.display()
            ))
        );
    }

    #[test]
    fn only_hermes_has_a_folder_of_which_some_places_may_be_shown() {
        let dir = testdir::TestDir::new("workroom-shown", "hermes-data");
        let home = std::fs::canonicalize(dir.path()).unwrap().join("home");
        let data = home.join(".hermes");
        for f in ["hermes-agent", "installs/a", "tools", "profiles/x"] {
            std::fs::create_dir_all(data.join(f)).unwrap();
        }
        symlink(data.join("profiles"), home.join("linked")).unwrap();
        symlink(&data, home.join("whole")).unwrap();
        let outside = |f: &Path| {
            Some(format!(
                "{} lies in Hermes' own folder outside its install (hermes-agent, installs, tools), where its \
                 settings and keys are",
                f.display()
            ))
        };
        let holds_it = |f: &Path| {
            Some(format!(
                "{} is or holds Hermes' own folder {}, where its keys and sign-ins are",
                f.display(),
                data.display()
            ))
        };
        let at = |f: &str| home.join(f);
        // The home folder is named first, then Hermes' folder, then a private place, then a key file.
        let private = [data.join("profiles"), data.join("tools")];
        std::fs::write(data.join("profiles/x/.env"), "K=v").unwrap();
        for (folder, said) in [
            (at(".hermes/hermes-agent"), None),
            (at(".hermes/installs/a"), None),
            (at(".hermes/profiles"), outside(&at(".hermes/profiles"))),
            (at(".hermes/profiles/x"), outside(&at(".hermes/profiles/x"))),
            (at("linked"), outside(&at("linked"))),
            (at(".hermes"), holds_it(&at(".hermes"))),
            (at("whole"), holds_it(&at("whole"))),
            (
                at(""),
                Some(format!("{} holds your whole home folder", at("").display())),
            ),
            (
                at(".hermes/tools"),
                Some(format!(
                    "{0} meets {0}, which an agent is shown nothing of",
                    at(".hermes/tools").display()
                )),
            ),
        ] {
            let got = hermes::folder_problem(&folder, &home, &data, &private);
            assert_eq!(got, said, "{}", folder.display());
        }
        // To Pi it is a folder like any other: Workroom names it among the private places.
        assert_eq!(pi::folder_problem(&data.join("tools"), &home, &[]), None);
    }

    #[test]
    fn an_entry_whose_kind_cannot_be_told_is_refused_not_passed_over() {
        let gone = std::io::Error::from(std::io::ErrorKind::NotFound);
        let said = is_folder(Err(gone), Path::new("/opt/a/venv/x")).unwrap_err();
        assert!(
            said.contains("/opt/a/venv/x") && said.contains("cannot be told"),
            "{said}"
        );
        let dir = std::fs::symlink_metadata("/").unwrap().file_type();
        assert_eq!(is_folder(Ok(dir), Path::new("/")), Ok(true));
    }
}
