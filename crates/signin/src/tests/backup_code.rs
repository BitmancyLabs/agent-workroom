//! The backup code: made, used, ended by a changed password, and guessed at.

use super::*;
use crate::backup_code::{file_for as code_file, made};

const NOT_IT: &str = "that is not the backup code";

/// A code as one looks, that nobody was given.
fn made_up_code() -> String {
    made_up().to_uppercase()[..29].to_string()
}

fn make(s: &SignIns, at: i64) -> String {
    let code = s.make_backup_code(AT_HOME, right(), HERE, at, ok_step);
    code.unwrap()
}

/// Whoever brings this code asks for this password.
fn with<'a>(code: &'a str, new: &'a str) -> Change<'a> {
    to(code, new)
}

/// The code is used by a browser somewhere, for a made-up password.
fn try_code(s: &SignIns, code: &str, at: i64) -> Result<Changed, (u16, String)> {
    let account = s.account().unwrap().unwrap();
    s.change_with_code(&account, with(code, &made_up()), at, ok_step)
}

#[test]
fn a_code_is_long_easy_to_copy_by_hand_and_another_each_time() {
    let (_dir, s, _set) = on_the_disk("code-looks");
    let at = now();
    let codes: Vec<String> = (0..40).map(|_| make(&s, at)).collect();
    for code in &codes {
        let groups: Vec<&str> = code.split('-').collect();
        assert!(
            groups.len() == 5 && groups.iter().all(|g| g.len() == 5),
            "{code}"
        );
        // 25 letters of 31 are 123 bits. None is read for another.
        let fine = |c: char| c.is_ascii_digit() || c.is_ascii_uppercase();
        assert!(!code.contains(['0', 'O', '1', 'I', 'L']), "{code}");
        assert!(code.replace('-', "").chars().all(fine), "{code}");
    }
    let one: std::collections::HashSet<&String> = codes.iter().collect();
    assert_eq!(one.len(), codes.len());
    // All 31 are used: 1000 letters without one of them happen in one run of 10^12.
    let letters: std::collections::HashSet<char> = codes.iter().flat_map(|c| c.chars()).collect();
    assert_eq!(letters.len(), 32, "31 and the dash");
}

#[test]
fn with_the_code_a_new_password_is_chosen_once_and_everybody_else_is_out() {
    let (dir, s, set) = on_the_disk("code-used");
    let at = now();
    let phone = s.sign_in(right(), &set, HERE, at).unwrap();
    assert_eq!(s.backup_code_made(&set), None);
    let code = make(&s, at - 3 * DAY);
    assert_eq!(s.backup_code_made(&set), Some(at - 3 * DAY));
    let file = code_file(Some(&dir.join("config.toml"))).unwrap();
    assert_eq!(file, dir.join("page-backup-code"));
    let mode = std::fs::metadata(&file).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
    let kept = std::fs::read_to_string(&file).unwrap();
    for part in code.split('-') {
        assert!(!kept.to_uppercase().contains(&format!(" {part}")) && !kept.contains(&code));
    }

    // Typed in small letters, with spaces, or with the long dashes a phone makes.
    let typed = format!(" {}\n", code.to_lowercase().replace('-', " \u{2013} "));
    let new = made_up();
    let steps = std::cell::RefCell::new(Vec::new());
    let write = |step| {
        steps.borrow_mut().push(step);
        Ok(())
    };
    let changed = s
        .change_with_code(&set, with(&typed, &new), at, write)
        .unwrap();
    assert_eq!(*steps.borrow(), [Step::Changed]);
    let now_set = s.account().unwrap().unwrap();
    assert_eq!(now_set.person, ADA);
    assert!(s.holds(&changed.token.unwrap(), &now_set, at));
    assert!(!s.holds(&phone, &now_set, at));
    assert_eq!(s.shown(AT_HOME, at).unwrap().len(), 1);
    assert_eq!(status(s.sign_in(right(), &now_set, HERE, at)), 401);
    assert_eq!(status(s.sign_in(&new, &now_set, HERE, at)), 200);

    // Used up; the new one holds, and is the only one in the file.
    let next = changed.code.expect("a new code");
    assert_ne!(next, code);
    assert_eq!(std::fs::read_to_string(&file).unwrap().lines().count(), 1);
    assert_eq!(s.backup_code_made(&now_set), Some(at));
    let (status, why) = try_code(&s, &code, at).unwrap_err();
    assert!(status == 401 && why.contains(NOT_IT), "{why}");
    assert!(try_code(&s, &next, at).unwrap().code.is_some());
}

#[test]
fn a_code_ends_with_the_password_it_was_made_under() {
    let (dir, s, set) = on_the_disk("code-ends");
    let settings = dir.join("config.toml");
    let at = now();
    // On the page: who had a code gets a new one, for the new password.
    let first = make(&s, at);
    let mine = s.sign_in(right(), &set, HERE, at).unwrap();
    let new = made_up();
    let changed = s
        .change(ada(&mine), to(right(), &new), at, ok_step)
        .unwrap();
    let second = changed.code.unwrap();
    assert_eq!(status(try_code(&s, &first, at)), 401);
    let set = s.account().unwrap().unwrap();
    assert_eq!(s.backup_code_made(&set), Some(at));

    // In the terminal, by an older Workroom, or cleared and set again: the file alone is changed there, and nothing is said
    // to the code's. Also when it is the same password again.
    let kept = std::fs::read(code_file(Some(&settings)).unwrap()).unwrap();
    crate::password::choose(Some(&settings), &new).unwrap();
    let set = s.account().unwrap().unwrap();
    assert!(s.backup_code_made(&set).is_none() && made(Some(&settings)).is_none());
    assert_eq!(status(try_code(&s, &second, at)), 401);
    assert_eq!(
        std::fs::read(code_file(Some(&settings)).unwrap()).unwrap(),
        kept
    );

    // Nor is it another person's with the same password.
    let code = s
        .make_backup_code(AT_HOME, &new, HERE, at, ok_step)
        .unwrap();
    assert_eq!(made(Some(&settings)), Some(at));
    let bens = Account {
        person: "ben".into(),
        hash: set.hash.clone(),
    };
    assert!(s.backup_code_made(&bens).is_none());
    let asked = with(&code, right());
    assert_eq!(status(s.change_with_code(&bens, asked, at, ok_step)), 401);

    crate::backup_code::forget(Some(&settings));
    assert!(!code_file(Some(&settings)).unwrap().exists());
}

#[test]
fn a_code_is_made_and_deleted_only_with_the_password_and_the_newer_one_holds() {
    let (dir, s, set) = on_the_disk("code-made");
    let at = now();
    let thief = s.sign_in(right(), &set, HERE, at).unwrap();
    let make_with = |who: Asks, given: &str| s.make_backup_code(who, given, HERE, at, ok_step);
    let delete_with = |who: Asks, given: &str| s.delete_backup_code(who, given, HERE, at, ok_step);
    let ben = Asks {
        person: "ben",
        token: None,
    };
    assert_eq!(status(make_with(ada(&thief), &made_up())), 401);
    assert_eq!(status(make_with(AT_HOME, &right()[..0])), 401);
    assert_eq!(status(make_with(ada("made up"), right())), 401);
    assert_eq!(status(make_with(ben, right())), 403);
    assert!(!dir.join("page-backup-code").exists());
    assert_eq!(status(delete_with(AT_HOME, right())), 404);

    let first = make_with(ada(&thief), right()).unwrap();
    let second = make_with(AT_HOME, right()).unwrap();
    assert_eq!(status(try_code(&s, &first, at)), 401);
    // Not written down: the one there was goes on.
    let no_record = s.make_backup_code(AT_HOME, right(), HERE, at, full);
    assert_eq!(status(no_record), 500);
    let no_record = s.delete_backup_code(AT_HOME, right(), HERE, at, full);
    assert_eq!(status(no_record), 500);
    assert_eq!(status(delete_with(ada(&thief), &made_up())), 401);
    assert_eq!(s.backup_code_made(&set), Some(at));
    assert_eq!(status(delete_with(AT_HOME, right())), 200);
    assert!(!dir.join("page-backup-code").exists());
    // Another address: this one has used its tries up.
    let account = s.account().unwrap().unwrap();
    let mut asked = with(&second, right());
    asked.from = "192.0.2.2";
    let (code, why) = s
        .change_with_code(&account, asked, at, ok_step)
        .unwrap_err();
    assert!(code == 401 && why.contains(NOT_IT));
}

/// Deleting the code says it is as it was when the file cannot go: a folder takes its place, and the answer says so.
/// Where the file only goes, nothing is refused.
#[test]
fn deleting_a_backup_code_says_it_when_the_file_cannot_go() {
    let at = now();
    let (dir, s, _set) = on_the_disk("code-deleted");
    make(&s, at);
    let file = code_file(Some(&dir.join("config.toml"))).unwrap();
    let steps = std::cell::RefCell::new(Vec::new());
    let record = |step: Step| {
        steps.borrow_mut().push(step);
        if step == Step::Changed {
            std::fs::remove_file(&file).unwrap();
            std::fs::create_dir(&file).unwrap();
        }
        Ok(())
    };
    let (code, why) = s
        .delete_backup_code(AT_HOME, right(), HERE, at, record)
        .unwrap_err();
    assert_eq!(code, 500);
    assert!(why.contains("as it was"), "{why}");
    assert_eq!(*steps.borrow(), [Step::Changed, Step::NotSaved]);
    assert!(file.is_dir(), "the folder stands where the file was");

    // Another folder: the file only goes, before the step is written down. Nothing is refused.
    let (dir, s, _set) = on_the_disk("code-gone-first");
    make(&s, at);
    let file = code_file(Some(&dir.join("config.toml"))).unwrap();
    let steps = std::cell::RefCell::new(Vec::new());
    let record = |step: Step| {
        steps.borrow_mut().push(step);
        if step == Step::Changed {
            std::fs::remove_file(&file).unwrap();
        }
        Ok(())
    };
    assert_eq!(
        status(s.delete_backup_code(AT_HOME, right(), HERE, at, record)),
        200
    );
    assert_eq!(*steps.borrow(), [Step::Changed]);
    assert!(!file.exists());
}

#[test]
fn with_no_password_there_is_nothing_to_make_a_code_for() {
    let (dir, settings) = settings("code-none");
    let s = SignIns::new(Some(settings.clone()));
    s.belongs_to(ADA);
    let none = s.make_backup_code(AT_HOME, right(), HERE, T0, ok_step);
    assert_eq!(status(none), 409);
    assert!(made(Some(&settings)).is_none() && !dir.join("page-backup-code").exists());
}

/// The same words whether there is a code or not, and the tries of the sign-in, however many come at once.
#[test]
fn a_wrong_code_is_a_wrong_guess_and_tells_nothing() {
    let (_dir, s, set) = on_the_disk("code-guesses");
    let at = now();
    let without = try_code(&s, &made_up_code(), at).unwrap_err();
    let code = make(&s, at);
    let with_one = try_code(&s, &made_up_code(), at).unwrap_err();
    assert_eq!(without, with_one);
    assert_eq!(status(try_code(&s, "", at)), 401);
    // A password too short is no guess: the code is not looked at.
    let short = made_up()[..14].to_string();
    let asked = with(&code, &short);
    assert_eq!(status(s.change_with_code(&set, asked, at, ok_step)), 400);
    // Two wrong passwords more, and neither the right code nor the right password is looked at.
    for _ in 0..2 {
        assert_eq!(status(s.sign_in(&made_up(), &set, HERE, at)), 401);
    }
    assert_eq!(status(try_code(&s, &code, at + 1)), 429);
    assert_eq!(status(s.sign_in(right(), &set, HERE, at + 1)), 429);
    let made = s.make_backup_code(AT_HOME, right(), HERE, at + 1, ok_step);
    assert_eq!(status(made), 429);
    assert_eq!(status(try_code(&s, &code, at + 60)), 200);

    let (_dir, s, _set) = on_the_disk("code-at-once");
    make(&s, at);
    let codes: Vec<u16> = std::thread::scope(|on| {
        let all: Vec<_> = (0..12)
            .map(|_| on.spawn(|| status(try_code(&s, &made_up_code(), at))))
            .collect();
        all.into_iter().map(|t| t.join().unwrap()).collect()
    });
    let checked = codes.iter().filter(|c| **c == 401).count();
    assert_eq!(checked, TRIES_PER_MINUTE, "{codes:?}");
}

/// Both are let through their check of the code, and only then does the first one go on.
#[test]
fn of_two_with_the_code_at_once_one_wins() {
    let (_dir, s, set) = on_the_disk("code-two");
    let at = now();
    let code = make(&s, at);
    let new = [made_up(), made_up()];
    let written = std::sync::atomic::AtomicUsize::new(0);
    let turn = s.hold_changes();
    let answers = std::thread::scope(|on| {
        let each = [0, 1].map(|i| {
            let (s, set, code, new, written) = (&s, &set, &code, &new, &written);
            on.spawn(move || {
                s.change_with_code(set, with(code, &new[i]), at, |_| {
                    written.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    Ok(())
                })
            })
        });
        // The code was made first, which is one.
        s.until_checked(3);
        drop(turn);
        each.map(|t| t.join().unwrap())
    });
    let won = answers.iter().position(Result::is_ok).expect("one wins");
    assert_eq!(answers[1 - won].as_ref().unwrap_err().0, 409);
    assert_eq!(written.into_inner(), 1, "only one is written down");
    let hash = s.account().unwrap().unwrap().hash;
    assert!(crate::password::verify(&new[won], &hash));
    let next = answers[won].as_ref().unwrap().code.as_ref().unwrap();
    assert_eq!(status(try_code(&s, next, at)), 200);
}

/// While one with the code stands before its turn, the password is changed in the terminal, or the code is replaced or
/// deleted by who knows the password.
#[test]
fn a_code_that_ended_meanwhile_changes_nothing() {
    let at = now();
    for what in ["terminal", "replaced", "deleted"] {
        let (dir, s, set) = on_the_disk(&format!("code-meanwhile-{what}"));
        let settings = dir.join("config.toml");
        let (code, theirs) = (make(&s, at), made_up());
        let terminal = crate::password::alone(Some(&settings)).unwrap();
        let next = crate::backup_code::file_for(Some(&settings)).unwrap();
        let answer = std::thread::scope(|on| {
            let page = on.spawn(|| try_code(&s, &code, at));
            s.until_checked(2);
            match what {
                "terminal" => drop(crate::password::choose(Some(&settings), &theirs).unwrap()),
                "deleted" => std::fs::remove_file(&next).unwrap(),
                _ => {
                    let (aside, other, _) = on_the_disk("code-meanwhile-other");
                    make(&other, at);
                    std::fs::copy(aside.join("page-backup-code"), &next).unwrap();
                }
            }
            drop(terminal);
            page.join().unwrap()
        });
        assert_eq!(status(answer), 409, "{what}");
        let hash = s.account().unwrap().unwrap().hash;
        let kept = if what == "terminal" { &theirs } else { right() };
        assert!(crate::password::verify(kept, &hash), "{what}");
        assert_eq!(hash == set.hash, what != "terminal");
    }
}

#[test]
fn what_cannot_be_written_down_or_saved_leaves_the_password_and_the_code() {
    let (dir, s, set) = on_the_disk("code-not-saved");
    let at = now();
    let mine = s.sign_in(right(), &set, HERE, at).unwrap();
    let code = make(&s, at);
    let new = made_up();
    let refused = s.change_with_code(&set, with(&code, &new), at, full);
    assert_eq!(status(refused), 500);
    // Each file is written beside itself first: a folder that is not empty is in its place.
    for name in ["page-password", "page-backup-code"] {
        let place = dir.join(format!(".{name}.{}.new", std::process::id()));
        std::fs::create_dir_all(place.join("in the way")).unwrap();
        for by_code in [true, false] {
            let steps = std::cell::RefCell::new(Vec::new());
            let write = |step| {
                steps.borrow_mut().push(step);
                Ok(())
            };
            let answer = match by_code {
                true => s.change_with_code(&set, with(&code, &new), at, write),
                false => s.change(ada(&mine), to(right(), &new), at, write),
            };
            let (status, why) = answer.unwrap_err();
            assert!(status == 500 && why.contains("as it was"), "{why}");
            assert!(!why.contains(&code) && !why.contains(&new));
            assert_eq!(*steps.borrow(), [Step::Changed, Step::NotSaved]);
            assert_eq!(s.account().unwrap().unwrap().hash, set.hash);
            assert!(s.holds(&mine, &set, at));
            assert_eq!(s.backup_code_made(&set), Some(at));
        }
        std::fs::remove_dir_all(&place).unwrap();
    }
    // The code itself still opens.
    assert_eq!(status(try_code(&s, &code, at)), 200);
}

/// Workroom stopped halfway through a change: whichever password is in place, its own code holds and the other's does not.
#[test]
fn a_stop_halfway_leaves_each_password_with_its_own_code() {
    let (dir, s, _set) = on_the_disk("code-halfway");
    let (password, codes) = (dir.join("page-password"), dir.join("page-backup-code"));
    let at = now();
    let code = make(&s, at);
    let before = [&password, &codes].map(|f| std::fs::read(f).unwrap());
    let changed = try_code(&s, &code, at).unwrap().code.unwrap();
    let after = [&password, &codes].map(|f| std::fs::read(f).unwrap());
    // As the file is from before the password is in its place until after it.
    let both = [&before[1][..], &after[1]].concat();
    for (hash, holds, not) in [(&before[0], &code, &changed), (&after[0], &changed, &code)] {
        std::fs::write(&password, hash).unwrap();
        std::fs::write(&codes, &both).unwrap();
        let again = SignIns::new(Some(dir.join("config.toml")));
        again.belongs_to(ADA);
        assert_eq!(status(try_code(&again, not, at)), 401);
        assert_eq!(status(try_code(&again, holds, at)), 200);
    }
}

#[test]
fn a_damaged_or_unreadable_file_is_no_code() {
    let (dir, s, set) = on_the_disk("code-damaged");
    let at = now();
    let code = make(&s, at);
    let file = dir.join("page-backup-code");
    let whole = std::fs::read_to_string(&file).unwrap();
    // One letter off in any of its words.
    let words: Vec<&str> = whole.trim_end().split(' ').collect();
    let mut damaged: Vec<Vec<u8>> = (0..words.len())
        .map(|n| {
            let mut words: Vec<String> = words.iter().map(|w| w.to_string()).collect();
            let last = words[n].pop().unwrap();
            words[n].push(if last == '1' { '2' } else { '1' });
            words.join(" ").into_bytes()
        })
        .collect();
    damaged.extend([
        Vec::new(),
        b"\n".to_vec(),
        whole.as_bytes()[..whole.len() / 2].to_vec(),
        [whole.as_bytes(), b"\xff\xfe"].concat(),
    ]);
    let from = |n: usize| format!("192.0.2.{n}");
    let none = |n: usize| {
        assert!(s.backup_code_made(&set).is_none(), "{n}");
        for typed in [&code[..], "", "x"] {
            let mut asked = with(typed, right());
            let from = from(n);
            asked.from = &from;
            let refused = s.change_with_code(&set, asked, at, ok_step);
            assert_eq!(status(refused), 401, "{n}");
        }
    };
    for (n, damaged) in damaged.iter().enumerate() {
        std::fs::write(&file, damaged).unwrap();
        none(n);
    }
    std::fs::remove_file(&file).unwrap();
    std::fs::create_dir(&file).unwrap();
    none(100);
    // The password goes on all the same.
    assert_eq!(status(s.sign_in(right(), &set, &from(101), at)), 200);
    std::fs::remove_dir(&file).unwrap();
    std::fs::write(&file, &whole).unwrap();
    assert_eq!(status(try_code(&s, &code, at)), 200);
}

/// What hides the files of the sign-in goes by [`FILES`]: a file more that is not in it would be in every backup.
#[test]
fn the_list_of_files_names_every_file_there_is() {
    let (dir, settings) = settings("all-files");
    let at = now();
    let s = SignIns::new(Some(settings));
    s.belongs_to(ADA);
    let setup = s.open_setup().unwrap();
    let chosen = s.set_up(&setup, right(), HERE, at, || Ok(())).unwrap();
    s.begin(chosen, chrome(), at).unwrap();
    make(&s, at);
    let there = std::fs::read_dir(&*dir).unwrap();
    let mut there: Vec<String> = there
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    there.sort();
    let mut listed = FILES.map(String::from);
    listed.sort();
    assert_eq!(there, listed);
}
