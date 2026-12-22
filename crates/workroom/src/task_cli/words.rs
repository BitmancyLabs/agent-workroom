//! The words after `workroom task COMMAND`, read: its own words in their order, and its options wherever they stand.

use std::collections::BTreeMap;

/// What a command was called with.
#[derive(Debug, Default, PartialEq)]
pub struct Given {
    pub words: Vec<String>,
    values: BTreeMap<String, String>,
    on: Vec<String>,
}

impl Given {
    /// Read `args`: `valued` are the options that take the next word as their value, `switches` those that stand
    /// alone. After `--` every word is the command's own, whatever it starts with; a lone `-` always is.
    pub fn read(args: &[String], valued: &[&str], switches: &[&str]) -> Result<Given, String> {
        let mut given = Given::default();
        let mut words = crate::cmdline::Words::new(args);
        while let Some(word) = words.next() {
            if word == "--" {
                given.words.extend(words.by_ref().map(str::to_string));
            } else if valued.contains(&word) {
                let value = words.value(word)?;
                if given.values.insert(word.to_string(), value).is_some() {
                    return Err(format!("{word} is there twice"));
                }
            } else if switches.contains(&word) {
                given.on.push(word.to_string());
            } else if word.starts_with('-') && word != "-" {
                return Err(format!(
                    "{word} is no option here (a text that starts with a dash goes after --)"
                ));
            } else {
                given.words.push(word.to_string());
            }
        }
        Ok(given)
    }

    pub fn value(&self, name: &str) -> Option<&str> {
        self.values.get(name).map(String::as_str)
    }

    pub fn on(&self, name: &str) -> bool {
        self.on.iter().any(|o| o == name)
    }

    /// The task's number: the first word.
    pub fn task(&self) -> Result<i64, String> {
        let word = self.words.first().ok_or("say which task: its number")?;
        match word.trim_start_matches('#').parse() {
            Ok(n) if n > 0 => Ok(n),
            _ => Err(format!("{word:?} is not the number of a task")),
        }
    }

    /// Nothing may stand after the first `n` words: a text without its quotes would lose all but its first word.
    pub fn at_most(&self, n: usize) -> Result<(), String> {
        match self.words.get(n) {
            Some(word) => Err(format!(
                "{word:?} is one word too many (put a text in quotes)"
            )),
            None => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(args: &[&str]) -> Result<Given, String> {
        let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
        Given::read(&args, &["--port", "--file"], &["--json"])
    }

    #[test]
    fn options_stand_anywhere_and_a_dash_or_what_follows_two_is_a_word() {
        let g = read(&[
            "5",
            "--json",
            "-",
            "--port",
            "7481",
            "--",
            "--not an option",
        ])
        .unwrap();
        assert_eq!(g.words, ["5", "-", "--not an option"]);
        assert_eq!((g.value("--port"), g.on("--json")), (Some("7481"), true));
        assert_eq!((g.value("--file"), g.task()), (None, Ok(5)));
    }

    #[test]
    fn what_is_not_known_is_refused_not_guessed() {
        assert!(read(&["--jsn"]).unwrap_err().contains("--jsn"));
        assert!(read(&["--port"]).unwrap_err().contains("needs a value"));
        assert!(read(&["--port", "1", "--port", "2"]).is_err());
        assert!(read(&[]).unwrap().task().is_err());
        assert!(read(&["five"]).unwrap().task().is_err());
        assert!(read(&["5", "fix", "it"]).unwrap().at_most(2).is_err());
    }
}
