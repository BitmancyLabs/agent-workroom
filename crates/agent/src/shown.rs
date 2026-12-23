#[cfg(test)]
mod tests {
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
}
