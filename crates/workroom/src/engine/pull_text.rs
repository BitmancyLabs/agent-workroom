//! What a pull request says: its title and its text, for a project whose finished work goes online (`finish_pull.rs`).
//!
//! - **What stood there at the press is what is sent.** The Finish carries both ([`Engine::pull_words_of`]), they are kept
//!   with the task's place in the line (`finish_line.says`), and nothing that is written later reaches the pull request. A
//!   Finish that carries none sends the task's title and one fixed sentence: never words that nobody was shown.
//! - **An agent only drafts.** Its tool `pull_request_text` keeps a title and a text (`pull_texts`) and changes nothing
//!   else. What the person wrote there it does not replace.
//! - **The words act online with the person's rights.** A name tells somebody, or starts a program there; `Closes #12`
//!   closes. So the person is told what the words do ([`does`]), the names in an agent's draft are marked as code, and what
//!   would keep the repository's checks from running is refused, as are tokens and characters that change how a text reads.
//! - **A pull request that is open keeps its words.** More work for it goes in without a look at them.
//!
//! Area: Finish.

use super::maker::{one_line, Sender};
use super::*;
use ledger::hex::sha256_hex;
use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};

/// The longest title and the longest text, in characters. GitHub takes 256 and 65,536; the text goes to its program as
/// one argument, which the system holds to 128 KiB.
const TITLE: usize = 200;
const TEXT: usize = 20_000;
/// The most of a repository's template that is read.
const TEMPLATE: usize = 40_000;
/// Where GitHub looks for a repository's template.
const FOLDERS: [&str; 3] = [".github/", "", "docs/"];
/// In the title, each of these keeps GitHub's checks from running: it is the first line of the commit that is sent.
const SKIPS: [&str; 5] = [
    "[skip ci]",
    "[ci skip]",
    "[no ci]",
    "[skip actions]",
    "[actions skip]",
];

/// The title and the text of a pull request.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(super) struct Words {
    pub title: String,
    pub text: String,
}

impl Words {
    /// As a row keeps them.
    pub fn kept(&self) -> String {
        json!({"title": self.title, "text": self.text}).to_string()
    }

    /// What a row keeps; None where it keeps none.
    pub fn of(kept: &str) -> Option<Words> {
        let v: Value = serde_json::from_str(kept).ok()?;
        Some(Words {
            title: v["title"].as_str()?.to_string(),
            text: v["text"].as_str()?.to_string(),
        })
    }

    /// A name for these very words: a command that sends them says with it which it was shown.
    fn mark(&self) -> String {
        sha256_hex(self.kept())[..12].to_string()
    }
}

/// What in a title, or in what a merge says, keeps GitHub's checks from running.
fn skips(title: &str) -> Option<&'static str> {
    let small = title.to_lowercase();
    SKIPS.into_iter().find(|s| small.contains(s))
}

/// What a pull request says that nobody wrote anything for. Of who sent it, it says only what is known, and no name.
pub(super) fn plain(task: &Value, sender: Sender) -> Words {
    let who = match sender {
        Sender::Person => ": a person read this change there and sent it",
        Sender::Program => ": a program sent this change for the person whose Workroom it is",
        Sender::Unknown => "",
    };
    let id = task["id"].as_i64().unwrap_or(0);
    let title = task["title"].as_str().unwrap_or("").split_whitespace();
    let title = title.collect::<Vec<_>>().join(" ");
    Words {
        title: if title.is_empty() || skips(&title).is_some() {
            format!("Workroom item T{id}")
        } else {
            subject_line(&title, TITLE)
        },
        text: format!("Finished in Workroom, item T{id}{who}."),
    }
}

/// The first character of a text that would change how the rest of it reads, or that says something nobody sees: one that
/// turns the direction, a tag (but not in the flags that are written with them), or a control character. The others that
/// have no width stay: some scripts and small pictures are written with them.
fn misleads(text: &str) -> Option<char> {
    let mut in_a_flag = false;
    for c in text.chars() {
        let tag = matches!(c, '\u{e0000}'..='\u{e007f}');
        let turns = matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
        let control = c.is_control() && !matches!(c, '\n' | '\t');
        if turns || control || (tag && !in_a_flag) {
            return Some(c);
        }
        in_a_flag = c == '\u{1f3f4}' || (tag && in_a_flag);
    }
    None
}

/// Words for a pull request as they may be sent, or why not.
pub(super) fn may_say(title: &str, text: &str) -> Result<Words, String> {
    let title = title.trim().to_string();
    let text = text.replace("\r\n", "\n").trim().to_string();
    if title.is_empty() {
        return Err("a pull request needs a title".into());
    }
    if !one_line(&title) || misleads(&title).is_some() {
        return Err("the title is one line, without characters that nobody can see".into());
    }
    for (what, words, most) in [("title", &title, TITLE), ("text", &text, TEXT)] {
        if words.chars().count() > most {
            return Err(format!("the {what} is longer than {most} characters"));
        }
        if !agent::keys::find(words).is_empty() {
            return Err(format!(
                "the {what} has what looks like a password or a key in it: take it out, it would be online"
            ));
        }
    }
    if let Some(c) = misleads(&text) {
        return Err(format!(
            "the text has a character that nobody can see and that can change how it reads (U+{:04X}): leave it out",
            c as u32
        ));
    }
    if let Some(skip) = skips(&title) {
        return Err(format!(
            "{skip} in the title keeps the repository's checks from running: leave it out"
        ));
    }
    Ok(Words { title, text })
}

fn read(text: &str) -> Parser<'_> {
    let on = Options::ENABLE_TABLES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_GFM;
    Parser::new_ext(text, on)
}

/// What a text says where it is no code, as GitHub reads it: one for each paragraph, heading or cell. In code GitHub
/// reads neither names nor `Closes`. A piece of code stands as a sign, what the marks of Markdown hide is as it is seen.
fn seen(text: &str) -> Vec<String> {
    let without_comments = |html: &str| {
        let mut out = String::new();
        let mut left = html;
        while let Some(at) = left.find("<!--") {
            out.push_str(&left[..at]);
            left = left[at..]
                .find("-->")
                .map_or("", |end| &left[at + end + 3..]);
        }
        out + left
    };
    let (mut out, mut now, mut html, mut code) = (Vec::new(), String::new(), String::new(), false);
    for event in read(text) {
        match event {
            Event::Start(Tag::CodeBlock(_)) => code = true,
            Event::End(TagEnd::CodeBlock) => code = false,
            Event::Text(_) if code => {}
            Event::Text(t) => now.push_str(&t),
            Event::Code(_) => now.push('\u{fffc}'),
            Event::SoftBreak | Event::HardBreak => now.push('\n'),
            Event::InlineHtml(t) => now.push_str(&without_comments(&t)),
            Event::Html(t) => html.push_str(&t),
            Event::End(
                TagEnd::Emphasis
                | TagEnd::Strong
                | TagEnd::Strikethrough
                | TagEnd::Link
                | TagEnd::Image,
            ) => {}
            Event::End(_) => {
                out.push(std::mem::take(&mut now));
                out.push(without_comments(&std::mem::take(&mut html)));
            }
            _ => {}
        }
    }
    out.push(now);
    out.retain(|t| !t.is_empty());
    out
}

/// The names in a piece of text that GitHub tells of it (`@ann`, `@acme/people`), as where they begin and end.
fn names(text: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let bytes = text.as_bytes();
    let part = |from: usize| {
        let long = |b: &&u8| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_');
        from + bytes[from..].iter().take_while(long).count()
    };
    for (at, _) in text.match_indices('@') {
        let before = at.checked_sub(1).map(|b| bytes[b]);
        // An address (`ann@example.com`) is no name.
        if before.is_some_and(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'/' | b'@')) {
            continue;
        }
        let mut end = part(at + 1);
        if end == at + 1 {
            continue;
        }
        if bytes.get(end) == Some(&b'/') && part(end + 1) > end + 1 {
            end = part(end + 1);
        }
        out.push((at, end));
    }
    out
}

/// The words that an agent wrote, with each name marked as code: GitHub then tells nobody, and starts nothing. The person
/// may take the marks off. An error where a name is written so that marks do not make it code.
fn names_marked(text: &str) -> Result<String, String> {
    let mut at = Vec::new();
    let mut code = false;
    for (event, range) in read(text).into_offset_iter() {
        match event {
            Event::Start(Tag::CodeBlock(_)) => code = true,
            Event::End(TagEnd::CodeBlock) => code = false,
            Event::Text(t) if !code && text[range.clone()] == *t => at.extend(
                names(&t)
                    .into_iter()
                    .map(|(a, b)| (range.start + a, range.start + b)),
            ),
            _ => {}
        }
    }
    let (mut out, mut from) = (String::new(), 0);
    for (start, end) in at {
        // `\@ann` is a name too, and `\`` is no mark.
        let before = &text[from..start];
        out.push_str(before.strip_suffix('\\').unwrap_or(before));
        out.push_str(&format!("`{}`", &text[start..end]));
        from = end;
    }
    out.push_str(&text[from..]);
    match told(&out).first() {
        None => Ok(out),
        Some(name) => Err(format!(
            "{name} would tell somebody online: write the name without its @, or leave it out"
        )),
    }
}

/// The names that a text tells of it.
fn told(text: &str) -> Vec<String> {
    let of = |t: &String| -> Vec<String> {
        names(t)
            .into_iter()
            .map(|(a, b)| t[a..b].to_string())
            .collect()
    };
    seen(text).iter().flat_map(of).collect()
}

/// What a piece of text closes when it is merged: `#12`, `acme/other#5`, or the address of one.
fn closes(text: &str) -> Vec<String> {
    let is_one = |word: &str| {
        let word = word.trim_end_matches(['.', ',', ';', ')', ':', '!']);
        let number = |n: &str| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit());
        let there = word.rsplit_once('#').is_some_and(|(repo, n)| {
            number(n) && (repo.is_empty() || repo.split('/').count() == 2)
        }) || word
            .get(..3)
            .is_some_and(|gh| gh.eq_ignore_ascii_case("gh-"))
            && number(&word[3..]);
        let address = word.starts_with("https://github.com/")
            && word
                .split('#')
                .next()
                .unwrap_or("")
                .rsplit_once("/issues/")
                .is_some_and(|(_, n)| number(n));
        (there || address).then(|| word.to_string())
    };
    let words: Vec<&str> = text.split_whitespace().collect();
    words
        .windows(2)
        .filter(|w| {
            let verb = w[0].trim_start_matches(['(', '*', '-', '_']);
            let verb = verb.trim_end_matches(':').to_lowercase();
            [
                "close", "closes", "closed", "fix", "fixes", "fixed", "resolve", "resolves",
                "resolved",
            ]
            .contains(&verb.as_str())
        })
        .filter_map(|w| is_one(w[1]))
        .collect()
}

/// What these words do online besides being read, each as a sentence.
pub(super) fn does(words: &Words) -> Vec<String> {
    let both = [&words.title, &words.text];
    let shut: Vec<String> = both
        .iter()
        .flat_map(|w| seen(w))
        .flat_map(|t| closes(&t))
        .collect();
    let told: Vec<String> = both.iter().flat_map(|w| told(w)).collect();
    let once = |all: Vec<String>| {
        let mut seen = HashSet::new();
        let all: Vec<String> = all.into_iter().filter(|w| seen.insert(w.clone())).collect();
        all.join(", ")
    };
    let mut out = Vec::new();
    if !shut.is_empty() {
        out.push(format!("Closes {} when it is merged.", once(shut)));
    }
    if !told.is_empty() {
        out.push(format!(
            "Tells {}, and starts a program there that listens to that name.",
            once(told)
        ));
    }
    match words.text.matches("<!--").count() {
        0 => {}
        1 => out.push("Has a comment that GitHub does not show.".into()),
        n => out.push(format!("Has {n} comments that GitHub does not show.")),
    }
    // Harmless here, but a repository may take this text into what a merge says, and GitHub goes by that.
    if let Some(skip) = skips(&words.text) {
        out.push(format!(
            "Has {skip}: where a merge takes this text along, no checks run for it."
        ));
    }
    out
}

/// The repository's own template for a pull request, as the task's work has it: where it is.
fn template_at(worktree: &Path) -> Option<String> {
    FOLDERS.iter().find_map(|folder| {
        worktree::names_in(worktree, "HEAD", folder)
            .into_iter()
            .find(|path| {
                let name = path[folder.len()..].to_lowercase();
                name == "pull_request_template.md" || name == "pull_request_template.txt"
            })
    })
}

fn template_of(worktree: &Path) -> Option<String> {
    let at = template_at(worktree)?;
    let (bytes, more) = worktree::blob_at(worktree, "HEAD", &at, TEMPLATE)?;
    let words = String::from_utf8(bytes).ok()?.replace("\r\n", "\n");
    let words = words.trim();
    (!more && !words.is_empty() && misleads(words).is_none()).then(|| words.to_string())
}

/// The tool that keeps a draft. `template`: where the repository's own is.
pub(super) fn tool(template: &str) -> Value {
    let follow = if template.is_empty() {
        "Say what changed and why, and how it was checked, in plain words.".to_string()
    } else {
        format!("The repository has a template for the text, {template}: read it, keep its headings and fill them in.")
    };
    json!({
        "name": "pull_request_text",
        "description": format!("Write the title and the text of the pull request that this task's work goes into. Nothing is sent: the person sees your draft when they press Finish, and may change it. Call it once your work is done, and again when later work makes it wrong; each call replaces the draft before. {follow} Follow what the repository says of titles, if it does. Say only what is so: what you did not check, you did not check."),
        "inputSchema": {"type": "object", "properties": {
            "title": {"type": "string", "description": format!("one line, at most {TITLE} characters")},
            "text": {"type": "string", "description": format!("Markdown, at most {TEXT} characters")},
        }, "required": ["title", "text"], "additionalProperties": false},
    })
}

/// What the server's instructions say of it.
pub(super) const INSTRUCTIONS: &str = "This task's finished work goes online as a pull request. Before you end the turn in which your work is done, call pull_request_text with its title and text.";

impl Engine {
    fn pull_draft(&self, task_id: i64) -> Option<Value> {
        self.db(|c| {
            db::one(
                c,
                // A turn that changed the work came after it: what it says may be old.
                "SELECT p.*, EXISTS (SELECT 1 FROM turns t JOIN sessions s ON s.id = t.session_id WHERE s.task_id = p.task_id \
                   AND t.id > p.turn_id AND t.commit_sha <> '') AS old FROM pull_texts p WHERE p.task_id = ?1",
                params![task_id],
            )
        })
        .ok()
        .flatten()
    }

    fn pull_draft_keep(&self, task_id: i64, words: &Words, by: &str, turn_id: i64) -> R<()> {
        self.db(|c| {
            db::exec(
                c,
                "INSERT INTO pull_texts (task_id, title, text, by, turn_id, ts) VALUES (?1, ?2, ?3, ?4, ?5, ?6) \
                 ON CONFLICT (task_id) DO UPDATE SET title = excluded.title, text = excluded.text, by = excluded.by, \
                   turn_id = excluded.turn_id, ts = excluded.ts",
                params![task_id, words.title, words.text, by, turn_id, now()],
            )
        })
        .map(|_| ())
    }

    /// The words that stand there when the person is asked, and whose they are (`agent`, `person`, or nobody's).
    fn pull_words_now(&self, task: &Value) -> (Words, String, bool) {
        let of = |row: &Value, key: &str| row[key].as_str().unwrap_or("").to_string();
        let fixed = plain(task, Sender::now());
        let Some(d) = self.pull_draft(task["id"].as_i64().unwrap_or(0)) else {
            return (fixed, String::new(), false);
        };
        let mut text = of(&d, "text");
        // Kept beside a title of somebody's own, the fixed sentence still goes by who sends it now.
        let all = [Sender::Person, Sender::Program, Sender::Unknown];
        if all.iter().any(|s| plain(task, *s).text == text) {
            text = fixed.text;
        }
        let title = of(&d, "title");
        (Words { title, text }, of(&d, "by"), d["old"] == 1)
    }

    /// What the person is asked of the words before they press Finish: `title`, `text`, `by` whom they are, `old` where the
    /// work changed after them, what they `do` online, `draft` (what names these very words), and the repository's own
    /// `template` where nobody wrote any.
    pub(super) fn pull_words_ask(&self, task: &Value) -> Value {
        let (words, by, old) = self.pull_words_now(task);
        let wt = Path::new(task["worktree"].as_str().unwrap_or(""));
        let template = if by.is_empty() { template_of(wt) } else { None };
        json!({"title": words.title, "text": words.text, "by": by, "old": old, "does": does(&words),
            "draft": words.mark(), "template": template})
    }

    /// What the request of a Finish has the pull request say, as it is kept with the task's place: `says` holds a title and
    /// a text, or `draft`, the name of those that its caller was shown. Empty where it says nothing of it.
    pub fn pull_words_of(&self, task_id: i64, body: &Value) -> R<String> {
        let says = &body["says"];
        if says.is_null() {
            return Ok(String::new());
        }
        let refused = |why: String| no(400, format!("Not finished: {why}."));
        if let Some(draft) = says["draft"].as_str() {
            let (words, _, _) = self.pull_words_now(&self.row("tasks", task_id)?);
            if words.mark() != draft {
                return Err(no(
                    409,
                    "Not finished: the pull request's title or text changed since you looked, or is another where a person sends it than where a program does. Look at them again.",
                ));
            }
            return may_say(&words.title, &words.text)
                .map(|w| w.kept())
                .map_err(refused);
        }
        let (Some(title), Some(text)) = (says["title"].as_str(), says["text"].as_str()) else {
            return Err(no(400, "`says` holds a title and a text, or a draft"));
        };
        may_say(title, text).map(|w| w.kept()).map_err(refused)
    }

    /// `POST /api/tasks/ID/pull-words`: what a title and a text would do online, and why they cannot be sent.
    pub fn pull_words_look(&self, task_id: i64, body: &Value) -> R<Value> {
        self.row("tasks", task_id)?;
        let of = |key: &str| body[key].as_str().unwrap_or("");
        Ok(match may_say(of("title"), of("text")) {
            Ok(words) => json!({"does": does(&words), "why": ""}),
            Err(why) => json!({"does": [], "why": why}),
        })
    }

    /// Keep what the person sent, so that it stands there again when the work comes back from the line. What they only
    /// passed on stays its writer's.
    pub(super) fn pull_words_sent(&self, task_id: i64, says: &str) -> R<()> {
        let Some(words) = Words::of(says) else {
            return Ok(());
        };
        let (now, _, _) = self.pull_words_now(&self.row("tasks", task_id)?);
        if now == words {
            return Ok(());
        }
        let last = self.db(|c| {
            db::one(
                c,
                "SELECT COALESCE(MAX(t.id), 0) AS id FROM turns t JOIN sessions s ON s.id = t.session_id WHERE s.task_id = ?1",
                params![task_id],
            )
        })?;
        let last = last.map_or(0, |t| t["id"].as_i64().unwrap_or(0));
        self.pull_draft_keep(task_id, &words, "person", last)
    }

    /// Whether the task's agent may draft the words now, and by which template (empty: the repository has none). Not in a
    /// turn of which nothing is kept, nor for work whose pull request is open: that keeps its words.
    pub(super) fn pull_text_for(&self, task_id: i64) -> Option<String> {
        self.newest_for(task_id)?;
        let task = self.row("tasks", task_id).ok()?;
        let project = self
            .row("projects", task["project_id"].as_i64().unwrap_or(0))
            .ok()?;
        let open = self.pull_row(task_id).is_some_and(|r| r["state"] == "open");
        if open || !self.pull_goes(task_id, &project) {
            return None;
        }
        let wt = Path::new(task["worktree"].as_str().unwrap_or(""));
        Some(template_at(wt).unwrap_or_default())
    }

    /// `pull_request_text`, called by the task's agent.
    pub(super) fn pull_text_call(&self, task_id: i64, turn_id: i64, args: &Value) -> R<String> {
        if self.pull_text_for(task_id).is_none() {
            return Err(no(404, "there is no tool \"pull_request_text\" here"));
        }
        if self
            .pull_draft(task_id)
            .is_some_and(|d| d["by"] == "person")
        {
            return Ok("The person wrote the title and the text themselves, so they stay as they are. If your work makes them wrong, say in your last message what should change.".into());
        }
        // Read as "", a text under another name would take the place of the one that was drafted before.
        if !args["text"].is_string() {
            return Err(no(
                400,
                "text: say the request's whole text; nothing was changed",
            ));
        }
        let of = |key: &str| args[key].as_str().unwrap_or("");
        let words = names_marked(of("title"))
            .and_then(|title| may_say(&title, &names_marked(of("text"))?))
            .map_err(|why| no(400, format!("Not kept: {why}.")))?;
        self.pull_draft_keep(task_id, &words, "agent", turn_id)?;
        Ok("Kept as a draft. The person sees it when they press Finish, and may change it. Nothing was sent.".into())
    }
}

#[cfg(test)]
#[path = "pull_text_tests.rs"]
mod tests;
