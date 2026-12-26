//! The reader of a workflow file: what it accepts, what it fills in and what it refuses.

use super::*;

/// The reading of one file: what is wrong is gathered, not stopped at, so a person sees all of it at once.
struct Reader {
    wrong: Vec<Said>,
    step: String,
}

impl Reader {
    fn no(&mut self, line: usize, text: impl Into<String>) {
        self.wrong.push(Said {
            line,
            step: self.step.clone(),
            text: text.into(),
        });
    }

    fn map<'a>(&mut self, item: &'a Item, what: &str) -> Option<&'a [Entry]> {
        match &item.node {
            Node::Map(entries) => Some(entries),
            other => {
                self.no(
                    item.line,
                    format!("{what} must be a map of keys, not {}", other.kind()),
                );
                None
            }
        }
    }

    fn list<'a>(&mut self, item: &'a Item, what: &str) -> Option<&'a [Item]> {
        match &item.node {
            Node::Seq(items) if items.len() <= MAX_LIST.max(MAX_STEPS) => Some(items),
            Node::Seq(_) => {
                self.no(item.line, format!("{what} is too long a list"));
                None
            }
            other => {
                self.no(
                    item.line,
                    format!("{what} must be a list, not {}", other.kind()),
                );
                None
            }
        }
    }

    fn text(&mut self, item: &Item, what: &str) -> Option<String> {
        match &item.node {
            Node::Str(s) => Some(s.clone()),
            Node::Int(_) | Node::Float(_) | Node::Bool(_) => {
                self.no(
                    item.line,
                    format!(
                        "{what} must be text, not {}: put it in quotes",
                        item.node.kind()
                    ),
                );
                None
            }
            other => {
                self.no(
                    item.line,
                    format!("{what} must be text, not {}", other.kind()),
                );
                None
            }
        }
    }

    /// One line of plain text, no longer than `max`.
    fn line(&mut self, item: &Item, what: &str, max: usize) -> Option<String> {
        let text = self.text(item, what)?;
        match agent_files::plain(what, &text, max) {
            Ok(()) => Some(text),
            Err(why) => {
                self.no(item.line, why);
                None
            }
        }
    }

    /// A fixed word.
    fn word(&mut self, item: &Item, what: &str) -> Option<String> {
        let text = self.text(item, what)?;
        if word_ok(&text) {
            Some(text)
        } else {
            self.no(item.line, format!("{what} {text:?} must be {WORD_RULE}"));
            None
        }
    }

    fn whole(&mut self, item: &Item, what: &str, min: i64, max: i64) -> Option<i64> {
        match item.node {
            Node::Int(n) if (min..=max).contains(&n) => Some(n),
            _ => {
                self.no(
                    item.line,
                    format!("{what} must be a whole number from {min} to {max}"),
                );
                None
            }
        }
    }

    /// Refuse each key that is not one of `known`.
    fn keys(&mut self, entries: &[Entry], known: &[&str], what: &str) {
        for e in entries {
            if !known.contains(&e.key.as_str()) {
                self.no(
                    e.line,
                    format!("{:?} is not a key {what} has ({})", e.key, known.join(", ")),
                );
            }
        }
    }

    fn action(&mut self, item: &Item) -> Option<Action> {
        let entries = match &item.node {
            Node::Str(word) => {
                return match word.as_str() {
                    "start_agent" => Some(Action::StartAgent),
                    "use_outcome" => Some(Action::UseOutcome),
                    "wait_for_person" => Some(Action::WaitForPerson),
                    RUN_CHECK => Some(Action::RunCheck),
                    RUN_QUICK_CHECK => Some(Action::RunQuickCheck),
                    w if VALUE_ACTIONS.contains(&w) => {
                        self.no(item.line, format!("{w} needs a value ({w}: ...)"));
                        None
                    }
                    other => {
                        self.no(
                            item.line,
                            format!(
                                "{other:?} is not an action ({}, {})",
                                PLAIN_ACTIONS.join(", "),
                                VALUE_ACTIONS.join(", ")
                            ),
                        );
                        None
                    }
                }
            }
            Node::Map(entries) => entries,
            other => {
                self.no(
                    item.line,
                    format!(
                        "an action is a word or a map of one key, not {}",
                        other.kind()
                    ),
                );
                return None;
            }
        };
        let [one] = entries.as_slice() else {
            self.no(
                item.line,
                "an action is one key with its value: write each action as its own item of the list",
            );
            return None;
        };
        match one.key.as_str() {
            "move_to" => self.word(&one.value, "move_to").map(Action::MoveTo),
            "run_command" => self.run_command(&one.value),
            "create_items" => self.create_items(&one.value),
            w if PLAIN_ACTIONS.contains(&w) => {
                self.no(
                    one.line,
                    format!("{w} takes no value: write the word alone"),
                );
                None
            }
            other => {
                self.no(
                    one.line,
                    format!(
                        "{other:?} is not an action ({}, {})",
                        PLAIN_ACTIONS.join(", "),
                        VALUE_ACTIONS.join(", ")
                    ),
                );
                None
            }
        }
    }

    fn run_command(&mut self, item: &Item) -> Option<Action> {
        if matches!(item.node, Node::Str(_) | Node::Seq(_)) {
            self.no(
                item.line,
                "run_command is a map: run_command: {run: [\"make\", \"test\"], timeout: 600}",
            );
            return None;
        }
        let entries = self.map(item, "run_command")?;
        self.keys(entries, &["run", "timeout", RUN_AGAIN], "run_command");
        let mut again = false;
        let mut run = None;
        let mut timeout = Some(DEFAULT_TIMEOUT);
        for e in entries {
            match e.key.as_str() {
                "run" => {
                    run = match &e.value.node {
                        Node::Str(_) => {
                            self.no(
                                e.value.line,
                                "run is a list of words, the program first ([\"make\", \"test\"]), never one line for a shell",
                            );
                            None
                        }
                        _ => self.list(&e.value, "run").and_then(|words| {
                            let read: Vec<Option<String>> = words
                                .iter()
                                .map(|w| {
                                    let text = self.text(w, "a word of run")?;
                                    if text.len() > MAX_ARG || text.contains('\0') {
                                        self.no(
                                            w.line,
                                            "a word of run is too long, or holds a NUL",
                                        );
                                        return None;
                                    }
                                    Some(text)
                                })
                                .collect();
                            let words: Vec<String> = read.into_iter().collect::<Option<_>>()?;
                            if words.first().is_none_or(|p| p.trim().is_empty()) {
                                self.no(e.value.line, "run must name a program as its first word");
                                return None;
                            }
                            Some(words)
                        }),
                    }
                }
                "timeout" => timeout = self.whole(&e.value, "timeout", 1, MAX_TIMEOUT),
                RUN_AGAIN => match e.value.node {
                    Node::Bool(b) => again = b,
                    _ => self.no(e.value.line, format!("{RUN_AGAIN} must be true or false")),
                },
                _ => {}
            }
        }
        if !entries.iter().any(|e| e.key == "run") {
            self.no(item.line, "run_command needs run, a list of words");
        }
        Some(Action::RunCommand {
            run: run?,
            timeout: timeout?,
            again,
        })
    }

    fn create_items(&mut self, item: &Item) -> Option<Action> {
        let items = self.list(item, "create_items")?;
        if items.is_empty() {
            self.no(item.line, "create_items needs at least one item");
            return None;
        }
        let mut out = Vec::new();
        let mut whole = true;
        for it in items {
            let Some(entries) = self.map(it, "an item of create_items") else {
                whole = false;
                continue;
            };
            self.keys(
                entries,
                &["title", "prompt", "workflow"],
                "an item of create_items",
            );
            let mut new = NewItem {
                title: String::new(),
                prompt: String::new(),
                workflow: String::new(),
            };
            for e in entries {
                let read = match e.key.as_str() {
                    "title" => self.line(&e.value, "title", 200).map(|t| new.title = t),
                    "prompt" => self.text(&e.value, "prompt").map(|t| {
                        if t.len() > agent_files::MAX_INSTRUCTIONS {
                            self.no(e.value.line, "an item's prompt is too long");
                        }
                        new.prompt = t
                    }),
                    "workflow" => self.word(&e.value, "workflow").map(|t| new.workflow = t),
                    _ => Some(()),
                };
                whole &= read.is_some();
            }
            if new.title.trim().is_empty() {
                self.no(it.line, "an item of create_items needs a title");
                whole = false;
            }
            out.push(new);
        }
        whole.then_some(Action::CreateItems(out))
    }

    fn schedule(&mut self, item: &Item) -> Option<Schedule> {
        let entries = self.map(item, "a schedule")?;
        self.keys(entries, &SCHEDULE_KEYS, "a schedule");
        let mut s = Schedule {
            overlap: OVERLAPS[0].into(),
            line: item.line,
            ..Schedule::default()
        };
        let mut whole = true;
        for e in entries {
            let v = &e.value;
            let read = match e.key.as_str() {
                "id" => self.word(v, "a schedule's id").map(|t| s.id = t),
                "cron" => self.text(v, "cron").and_then(|t| {
                    match crate::cron::Cron::parse(&t) {
                        Ok(_) => {
                            s.cron = t;
                            Some(())
                        }
                        Err(why) => {
                            self.no(v.line, format!("cron: {why}"));
                            None
                        }
                    }
                }),
                "tz" => self.text(v, "tz").and_then(|t| {
                    if crate::cron::zone_name_ok(&t) {
                        s.tz = if t == "UTC" { String::new() } else { t };
                        Some(())
                    } else {
                        self.no(v.line, format!("tz {t:?} is not a time zone's name (such as Europe/Berlin, or UTC)"));
                        None
                    }
                }),
                "title" => self.line(v, "title", 200).map(|t| s.title = t),
                "prompt" => self.text(v, "prompt").map(|t| {
                    if t.len() > agent_files::MAX_INSTRUCTIONS {
                        self.no(v.line, "a schedule's prompt is too long");
                    }
                    s.prompt = t
                }),
                "project" => self
                    .text(v, "project")
                    .and_then(|t| {
                        if word_ok(&t) {
                            s.project = t;
                            Some(())
                        } else {
                            self.no(
                                v.line,
                                format!("project {t:?} must be {WORD_RULE}: the word a project carries in the settings of the machine (intake = \"WORD\"), never a folder"),
                            );
                            None
                        }
                    }),
                "agent" => self.word(v, "agent").map(|t| s.agent = t),
                "step" => self.word(v, "a schedule's step").map(|t| s.step = t),
                "overlap" => self.text(v, "overlap").and_then(|t| {
                    if OVERLAPS.contains(&t.as_str()) {
                        s.overlap = t;
                        Some(())
                    } else {
                        self.no(v.line, format!("overlap is {}, not {t:?}", OVERLAPS.join(" or ")));
                        None
                    }
                }),
                _ => Some(()),
            };
            whole &= read.is_some();
        }
        for (what, empty) in [
            ("an id", s.id.is_empty()),
            ("a cron line (cron: \"0 9 * * 1-5\")", s.cron.is_empty()),
            ("a title", s.title.trim().is_empty()),
            (
                "a project (the word a project carries in the settings of the machine)",
                s.project.is_empty(),
            ),
        ] {
            // What could not be read is said already.
            if empty && whole {
                self.no(item.line, format!("a schedule needs {what}"));
                whole = false;
            }
        }
        whole.then_some(s)
    }

    /// One step: its id, its other keys in the file's order, then the keys it lacks. A step it names is only read
    /// as a word here: whether it is there is looked at when every step is read (`check_named_steps`).
    fn step(&mut self, item: &Item) -> Option<Step> {
        let entries = self.map(item, "a step")?;
        let mut step = Step {
            max_visits: DEFAULT_MAX_VISITS,
            ask_again: DEFAULT_ASK_AGAIN,
            manual: true,
            access: ACCESS[0].to_string(),
            line: item.line,
            ..Step::default()
        };
        // The id first, so everything else that is wrong is said with the step it is in.
        match entry(entries, "id") {
            Some(e) => step.id = self.word(&e.value, "a step's id").unwrap_or_default(),
            None => self.no(item.line, "a step needs an id"),
        }
        self.step = step.id.clone();
        self.keys(entries, &STEP_KEYS, "a step");
        for e in entries {
            self.step_key(e, &mut step);
        }
        self.step_lacks(entries, &step);
        self.step.clear();
        Some(step)
    }

    /// One key of a step, read into it. A value that is refused leaves what the step has when it does not say.
    fn step_key(&mut self, e: &Entry, step: &mut Step) {
        let v = &e.value;
        match e.key.as_str() {
            "name" => step.name = self.line(v, "name", MAX_NAME).unwrap_or_default(),
            "about" => step.about = self.line(v, "about", MAX_ABOUT).unwrap_or_default(),
            "category" => {
                step.category = self.one_of(v, "category", &CATEGORIES).unwrap_or_default()
            }
            "agent" => step.agent = self.agent_id(v).unwrap_or_default(),
            "prompt" => step.prompt = self.prompt_path(v).unwrap_or_default(),
            "access" => {
                if let Some(access) = self.one_of(v, "access", &ACCESS) {
                    step.access = access;
                }
            }
            "conversation" => {
                step.conversation = self
                    .one_of(v, "conversation", &CONVERSATIONS)
                    .unwrap_or_default()
            }
            "show" => step.show = self.words(v, "show", &SHOWS),
            "beside" => step.beside = self.words(v, "beside", &BESIDE),
            "stop_rest_on" => step.stop_rest_on = self.names(v, "stop_rest_on", "word"),
            "independent_of" => step.independent_of = self.names(v, "independent_of", "step"),
            "max_items" => {
                step.max_items = self
                    .whole(v, "max_items", 1, MAX_ITEMS_LIMIT)
                    .unwrap_or_default()
            }
            "max_visits" => {
                step.max_visits = self
                    .whole(v, "max_visits", 1, MAX_VISITS)
                    .unwrap_or(DEFAULT_MAX_VISITS)
            }
            "on_cap" => step.on_cap = self.word(v, "on_cap").unwrap_or_default(),
            "stall_after" => {
                (step.stall_after, step.stall_secs) = self.stall_after(v).unwrap_or_default()
            }
            "on_stall" => step.on_stall = self.word(v, "on_stall").unwrap_or_default(),
            "ask_again" => {
                step.ask_again = self
                    .whole(v, "ask_again", 0, MAX_ASK_AGAIN)
                    .unwrap_or(DEFAULT_ASK_AGAIN)
            }
            "manual" => match v.node {
                Node::Bool(b) => step.manual = b,
                _ => self.no(v.line, "manual must be true or false"),
            },
            "on" => step.on = self.triggers(v),
            "outcomes" => step.outcomes = self.outcomes(v),
            // The id is read already, and a key that is not known is refused already.
            _ => {}
        }
    }

    /// The keys a step must have, and the two that go together.
    fn step_lacks(&mut self, entries: &[Entry], step: &Step) {
        let has = |key: &str| entry(entries, key).is_some();
        if !has("name") {
            self.no(step.line, "a step needs a name");
        } else if step.name.trim().is_empty() && !self.name_refused() {
            self.no(step.line, "a step's name is empty");
        }
        if has("stall_after") != has("on_stall") {
            self.no(
                step.line,
                "stall_after and on_stall go together: how long an item may stay here with nothing running, and the step it then goes to",
            );
        }
        if !has("category") {
            self.no(
                step.line,
                format!("a step needs a category ({})", CATEGORIES.join(", ")),
            );
        }
    }

    /// Was a name refused already? Then one that came out empty is not said to be empty too. This looks at all
    /// that was said so far, of the whole file and not of one step: after a refused name, no later step's empty
    /// name is said.
    fn name_refused(&self) -> bool {
        self.wrong.iter().any(|w| w.text.starts_with("name"))
    }

    /// One of the words Workroom has for a key.
    fn one_of(&mut self, item: &Item, what: &str, known: &[&str]) -> Option<String> {
        let text = self.text(item, what)?;
        if known.contains(&text.as_str()) {
            return Some(text);
        }
        self.no(
            item.line,
            format!("{what} {text:?} is not one of {}", known.join(", ")),
        );
        None
    }

    fn agent_id(&mut self, item: &Item) -> Option<String> {
        let id = self.text(item, "agent")?;
        if agent_files::id_ok(&id) {
            return Some(id);
        }
        self.no(
            item.line,
            format!("agent {id:?} must be the id of a named agent of this organization: lower-case letters, digits and dashes"),
        );
        None
    }

    fn prompt_path(&mut self, item: &Item) -> Option<String> {
        let path = self.text(item, "prompt")?;
        match prompt_path_ok(&path) {
            Ok(()) => Some(path),
            Err(why) => {
                self.no(item.line, why);
                None
            }
        }
    }

    /// A time limit as the file writes it, and in seconds.
    fn stall_after(&mut self, item: &Item) -> Option<(String, i64)> {
        let text = self.text(item, "stall_after")?;
        match stall_secs(&text) {
            Some(secs) => Some((text, secs)),
            None => {
                self.no(item.line, format!("stall_after {text:?} must be a whole number of minutes, hours or days, such as 45m, 2h or 3d, from 1m to 30d"));
                None
            }
        }
    }

    /// The words of a list (`show`, `beside`) that are known, each once.
    fn words(&mut self, item: &Item, what: &str, known: &[&str]) -> Vec<String> {
        let mut words = Vec::new();
        for w in self.list(item, what).unwrap_or_default() {
            match self.text(w, &format!("a word of {what}")) {
                Some(t) if !known.contains(&t.as_str()) => self.no(
                    w.line,
                    format!("{what} {t:?} is not one of {}", known.join(", ")),
                ),
                Some(t) if words.contains(&t) => self.no(w.line, format!("{what} has {t:?} twice")),
                Some(t) => words.push(t),
                None => {}
            }
        }
        words
    }

    /// The steps or words that the key `what` names, each once. Whether there are such is looked at once the whole file
    /// is read.
    fn names(&mut self, item: &Item, what: &str, kind: &str) -> Vec<String> {
        let mut names = Vec::new();
        let words = self.list(item, what).unwrap_or_default();
        if words.len() > MAX_LIST {
            self.no(
                item.line,
                format!("{what} names at most {MAX_LIST} {kind}s"),
            );
        }
        for w in words {
            match self.word(w, &format!("a {kind} of {what}")) {
                Some(t) if names.contains(&t) => {
                    self.no(w.line, format!("{what} names {t:?} twice"))
                }
                Some(t) => names.push(t),
                None => {}
            }
        }
        names
    }

    /// The triggers of `on`, each with its actions.
    fn triggers(&mut self, item: &Item) -> Vec<(String, Vec<Action>)> {
        let mut on = Vec::new();
        for t in self.map(item, "on").unwrap_or_default() {
            if !TRIGGERS.contains(&t.key.as_str()) {
                self.no(
                    t.line,
                    format!("{:?} is not a trigger ({})", t.key, TRIGGERS.join(", ")),
                );
                continue;
            }
            let Some(actions) = self.list(&t.value, &format!("on.{}", t.key)) else {
                continue;
            };
            if actions.len() > MAX_LIST {
                self.no(t.line, format!("on.{} has too many actions", t.key));
                continue;
            }
            let read = actions.iter().filter_map(|a| self.action(a)).collect();
            on.push((t.key.clone(), read));
        }
        on
    }

    /// The outcome words, each with the step it leads to.
    fn outcomes(&mut self, item: &Item) -> Vec<(String, String)> {
        let mut outcomes = Vec::new();
        let words = self.map(item, "outcomes").unwrap_or_default();
        if words.len() > MAX_LIST {
            self.no(item.line, "outcomes has too many words");
            return outcomes;
        }
        for w in words {
            if !word_ok(&w.key) {
                self.no(
                    w.line,
                    format!("the outcome word {:?} must be {WORD_RULE}", w.key),
                );
                continue;
            }
            if let Some(to) = self.word(&w.value, "an outcome's step") {
                outcomes.push((w.key.clone(), to));
            }
        }
        outcomes
    }

    /// The whole file: its keys in this order, whatever the file's own is.
    fn workflow(&mut self, stem: &str, entries: &[Entry]) -> Workflow {
        self.keys(entries, &KEYS, "a workflow");
        self.schema(entry(entries, "schema"));
        let id = self.workflow_id(entry(entries, "id"), stem);
        let name = self.workflow_name(entry(entries, "name"));
        let about = entry(entries, "about")
            .and_then(|e| self.line(&e.value, "about", MAX_ABOUT))
            .unwrap_or_default();
        let (workspace, workspace_line) = self.workspace(entry(entries, "workspace"), stem);
        let start = self.start(entry(entries, "start"));
        let stop_new_when_waiting = entry(entries, "stop_new_when_waiting")
            .and_then(|e| self.whole(&e.value, "stop_new_when_waiting", 1, MAX_ITEMS_LIMIT))
            .unwrap_or_default();
        let steps = self.steps(entry(entries, "steps"));
        let schedules = self.schedules(entry(entries, "schedules"));
        Workflow {
            id,
            name,
            about,
            workspace,
            workspace_line,
            start,
            stop_new_when_waiting,
            steps,
            schedules,
        }
    }

    fn schema(&mut self, e: Option<&Entry>) {
        match e {
            Some(e) if e.value.node == Node::Int(SCHEMA) => {}
            Some(e) => self.no(
                e.value.line,
                format!("schema must be {SCHEMA}: this Workroom reads no other"),
            ),
            None => self.no(0, format!("the file has no schema (schema: {SCHEMA})")),
        }
    }

    fn workflow_id(&mut self, e: Option<&Entry>, stem: &str) -> String {
        let Some(e) = e else {
            self.no(0, "the file has no id (the file's name without .yaml)");
            return String::new();
        };
        let Some(id) = self.word(&e.value, "id") else {
            return String::new();
        };
        if id != stem {
            self.no(
                e.value.line,
                format!("id is {id:?} and the file is {stem}.yaml: they must be the same"),
            );
        }
        id
    }

    fn workflow_name(&mut self, e: Option<&Entry>) -> String {
        let Some(e) = e else {
            self.no(0, "the file has no name");
            return String::new();
        };
        let name = self.line(&e.value, "name", MAX_NAME).unwrap_or_default();
        if name.trim().is_empty() && !self.name_refused() {
            self.no(e.value.line, "a workflow's name is empty");
        }
        name
    }

    /// The workspace the file says it is for, and the line it says it on. Whether it is there is `check_in`.
    fn workspace(&mut self, e: Option<&Entry>, stem: &str) -> (String, usize) {
        let Some(e) = e else {
            return Default::default();
        };
        let id = self.text(&e.value, "workspace").unwrap_or_default();
        if stem == ORG_DEFAULT {
            self.no(
                e.line,
                "default.yaml is what every project of the organization gets, so it is for no workspace: take this line \
                 out, or give the workflow a name of its own",
            );
        } else if !id.is_empty() && !orgs::id_ok(&id) {
            self.no(
                e.value.line,
                format!("workspace is the id of a workspace, its folder's name, not {id:?}"),
            );
        }
        (id, e.line)
    }

    fn start(&mut self, e: Option<&Entry>) -> String {
        let Some(e) = e else {
            self.no(
                0,
                "the file has no start (the id of the step a new item is in)",
            );
            return String::new();
        };
        self.word(&e.value, "start").unwrap_or_default()
    }

    fn steps(&mut self, e: Option<&Entry>) -> Vec<Step> {
        let Some(e) = e else {
            self.no(0, "the file has no steps");
            return Vec::new();
        };
        let Some(items) = self.list(&e.value, "steps") else {
            return Vec::new();
        };
        if items.is_empty() {
            self.no(e.value.line, "a workflow needs at least one step");
        }
        if items.len() > MAX_STEPS {
            self.no(e.value.line, format!("more than {MAX_STEPS} steps"));
        }
        items
            .iter()
            .take(MAX_STEPS)
            .filter_map(|item| self.step(item))
            .collect()
    }

    fn schedules(&mut self, e: Option<&Entry>) -> Vec<Schedule> {
        let mut schedules: Vec<Schedule> = Vec::new();
        let Some(e) = e else {
            return schedules;
        };
        let items = self.list(&e.value, "schedules").unwrap_or_default();
        if items.len() > MAX_SCHEDULES {
            self.no(e.value.line, format!("more than {MAX_SCHEDULES} schedules"));
        }
        for item in items.iter().take(MAX_SCHEDULES) {
            let Some(s) = self.schedule(item) else {
                continue;
            };
            if schedules.iter().any(|x| x.id == s.id) {
                self.no(s.line, format!("the schedule id {:?} is there twice", s.id));
            }
            schedules.push(s);
        }
        schedules
    }
}

/// The key of a map, where it is there. No key is there twice: `yaml::load` refuses that.
fn entry<'a>(entries: &'a [Entry], key: &str) -> Option<&'a Entry> {
    entries.iter().find(|e| e.key == key)
}

/// A workflow that was read, and what is worth a word about it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Parsed {
    pub workflow: Workflow,
    pub warnings: Vec<Said>,
}

/// The lines of a workflow file's text that hold something that looks like a key, a token or a password. The file
/// is in an organization's folder, which people copy and keep in git, so nothing of the kind stays in it: the
/// value itself is never said back, only the line it is on.
pub(super) fn secret_lines(text: &str) -> Vec<usize> {
    text.lines()
        .enumerate()
        .filter(|(_, line)| agent::mcp::looks_like_key(line))
        .map(|(n, _)| n + 1)
        .collect()
}

/// Read a workflow file. `stem` is the file's name without `.yaml`, which the file's own `id` must equal. This
/// looks at the text alone: whether its agents and prompts are there is `check_in`.
///
/// 1. The text as a whole (`check_text`, `load`): what is wrong here ends the reading.
/// 2. Its keys (`Reader::workflow`): each value by itself, and the keys that are lacking.
/// 3. The steps that are named (`check_named_steps`), which needs all of them read.
///
/// What 2 and 3 find is told together, by its line. Things on one line stay in the order they were found, so the
/// order of the checks is part of what a person reads.
pub fn parse(stem: &str, text: &str) -> Result<Parsed, Vec<Said>> {
    check_text(text)?;
    let doc = load(text)?;
    let mut r = Reader {
        wrong: Vec::new(),
        step: String::new(),
    };
    let Some(entries) = r.map(&doc, "a workflow file") else {
        return Err(r.wrong);
    };
    let workflow = r.workflow(stem, entries);
    let start_line = entry(entries, "start").map_or(0, |e| e.value.line);
    let mut wrong = r.wrong;
    check_named_steps(&workflow, start_line, &mut wrong);
    if !wrong.is_empty() {
        wrong.sort_by_key(|s| s.line);
        return Err(wrong);
    }
    let warnings = workflow.warnings();
    Ok(Parsed { workflow, warnings })
}

/// What a reader that knows the words `known` for a key says of another one: what an older Workroom's does of a word
/// that came after it.
#[cfg(test)]
pub(super) fn word_refused(key: &str, word: &str, known: &[&str]) -> Option<String> {
    let mut r = Reader {
        wrong: Vec::new(),
        step: String::new(),
    };
    let doc = load(&format!("{key}: {word}\n")).ok()?;
    let said = r
        .map(&doc, "a step")
        .map(|entries| r.one_of(&entries[0].value, key, known));
    assert_eq!(said, Some(r.wrong.is_empty().then(|| word.to_string())));
    r.wrong.pop().map(|s| s.text)
}

/// Something wrong that is of no step.
fn of_file(line: usize, text: impl Into<String>) -> Said {
    Said {
        line,
        step: String::new(),
        text: text.into(),
    }
}

/// Something wrong with a step that was read, said on the line the step starts on.
fn of_step(step: &Step, text: impl Into<String>) -> Said {
    Said {
        line: step.line,
        step: step.id.clone(),
        text: text.into(),
    }
}

/// What is looked at before the file is read at all: how long it is, and that no key is in it. A text with a key
/// in it is refused whatever else it says.
fn check_text(text: &str) -> Result<(), Vec<Said>> {
    if text.len() > MAX_TEXT {
        let why = format!("the file is longer than {} KB", MAX_TEXT >> 10);
        return Err(vec![of_file(0, why)]);
    }
    let refused: Vec<Said> = secret_lines(text)
        .into_iter()
        .map(|line| {
            of_file(
                line,
                "the text looks like a key, a token or a password; keep it out of the workflow file, which \
                 travels with the organization's folder",
            )
        })
        .collect();
    if refused.is_empty() {
        Ok(())
    } else {
        Err(refused)
    }
}

/// The text as YAML. `yaml::load` says "line N: ..." itself: the line is taken out of its words.
fn load(text: &str) -> Result<Item, Vec<Said>> {
    yaml::load(text).map_err(|why| {
        let (line, rest) = why
            .strip_prefix("line ")
            .and_then(|r| r.split_once(": "))
            .and_then(|(n, rest)| Some((n.parse().ok()?, rest)))
            .unwrap_or((0, why.as_str()));
        vec![of_file(line, rest)]
    })
}

/// Every step that is named is there and is one that may be named in that place, and no id is there twice.
/// `start_line` is the line of the file's `start`, which a `Workflow` does not keep.
fn check_named_steps(w: &Workflow, start_line: usize, wrong: &mut Vec<Said>) {
    check_ids_once(w, wrong);
    if !is_there(w, &w.start) {
        wrong.push(of_file(start_line, not_there("start", &w.start)));
    }
    check_schedule_steps(w, wrong);
    check_steps_lead_somewhere(w, wrong);
    check_time_limits(w, wrong);
    check_item_limits(w, wrong);
    check_independent_of_others(w, wrong);
    check_beside(w, wrong);
    check_stop_rest_on(w, wrong);
}

/// Is a named step there? No name is none to look for: it was not given, or was refused when it was read.
fn is_there(w: &Workflow, id: &str) -> bool {
    id.is_empty() || w.step(id).is_some()
}

fn not_there(what: &str, id: &str) -> String {
    format!("{what} names the step {id:?}, which is not there")
}

fn check_ids_once(w: &Workflow, wrong: &mut Vec<Said>) {
    let mut seen = BTreeSet::new();
    for s in &w.steps {
        if !s.id.is_empty() && !seen.insert(&s.id) {
            wrong.push(of_step(s, format!("the step id {:?} is there twice", s.id)));
        }
    }
}

/// A schedule's step is one a person could move an item into: there, not final, and not one only a move of the
/// workflow's own leads to.
fn check_schedule_steps(w: &Workflow, wrong: &mut Vec<Said>) {
    for sc in w.schedules.iter().filter(|sc| !sc.step.is_empty()) {
        let why = match w.step(&sc.step) {
            None => not_there(&format!("the schedule {:?}", sc.id), &sc.step),
            Some(s) if !s.manual || s.is_final() => format!(
                "the schedule {:?} makes its items in {:?}, a step {}: name a step an item may be moved into",
                sc.id,
                sc.step,
                if s.manual { "that ends the work" } else { "only the workflow's own moves lead to (manual: false)" }
            ),
            Some(_) => continue,
        };
        wrong.push(of_file(sc.line, why));
    }
}

/// Every step another step names is there.
fn check_steps_lead_somewhere(w: &Workflow, wrong: &mut Vec<Said>) {
    for s in &w.steps {
        let mut named = |what: &str, to: &str| {
            if !is_there(w, to) {
                wrong.push(of_step(s, not_there(what, to)));
            }
        };
        named("on_cap", &s.on_cap);
        named("on_stall", &s.on_stall);
        for to in &s.independent_of {
            named("independent_of", to);
        }
        for (word, to) in &s.outcomes {
            named(&format!("the outcome {word}"), to);
        }
        for (trigger, actions) in &s.on {
            for a in actions {
                if let Action::MoveTo(to) = a {
                    named(&format!("move_to in on.{trigger}"), to);
                }
            }
        }
    }
}

/// A step with a time limit is not final, and sends an item to another step than itself.
fn check_time_limits(w: &Workflow, wrong: &mut Vec<Said>) {
    for s in w.steps.iter().filter(|s| !s.on_stall.is_empty()) {
        if s.is_final() {
            wrong.push(of_step(
                s,
                "a final step has no time limit: an item that has ended stays where it is",
            ));
        } else if s.on_stall == s.id {
            wrong.push(of_step(s, "on_stall names the step itself: name the step an item goes to when it has stayed here too long"));
        }
    }
}

/// A step that ends the work holds everything that ended in it, so a limit there would only ever fill up.
fn check_item_limits(w: &Workflow, wrong: &mut Vec<Said>) {
    for s in w.steps.iter().filter(|s| s.max_items > 0 && s.is_final()) {
        wrong.push(of_step(
            s,
            "a final step has no limit on its items: what has ended stays there, and would fill it for good (leave max_items out)",
        ));
    }
}

fn check_independent_of_others(w: &Workflow, wrong: &mut Vec<Said>) {
    for s in w.steps.iter().filter(|s| s.independent_of.contains(&s.id)) {
        wrong.push(of_step(
            s,
            "independent_of names the step itself: name the steps whose agent may not take a turn here",
        ));
    }
}

/// The words that settle a step at once are words it goes on by, where two things run at the same time.
fn check_stop_rest_on(w: &Workflow, wrong: &mut Vec<Said>) {
    for s in w.steps.iter().filter(|s| !s.stop_rest_on.is_empty()) {
        if s.beside.is_empty() {
            wrong.push(of_step(
                s,
                "stop_rest_on needs beside: [run_check] or [run_quick_check]: nothing else runs in this step that could be stopped",
            ));
        }
        for word in &s.stop_rest_on {
            if !s.outcomes.iter().any(|(w, _)| w == word) {
                wrong.push(of_step(
                    s,
                    format!("stop_rest_on names {word:?}, which is no outcome of the step"),
                ));
            }
        }
    }
}

/// What goes on beside a step's agent needs an agent that changes nothing, so that both look at the same work, and
/// that says a word, which is followed once both have ended.
fn check_beside(w: &Workflow, wrong: &mut Vec<Said>) {
    for s in w.steps.iter().filter(|s| !s.beside.is_empty()) {
        let used =
            s.on.iter()
                .any(|(t, acts)| t == "turn_end" && acts.contains(&Action::UseOutcome));
        let beside = s.beside[0].as_str();
        let (the, words) = (check_name(beside), check_words(beside));
        let [fine, wrong_word, not_run] = words;
        let in_a_list = [
            (RUN_CHECK, Action::RunCheck),
            (RUN_QUICK_CHECK, Action::RunQuickCheck),
        ]
        .into_iter()
        .find(|(_, action)| s.acts(action))
        .map(|(name, _)| name);
        let finds_nothing_wrong = if beside == RUN_CHECK {
            "passes"
        } else {
            "finds nothing"
        };
        for (lacks, why) in [
            (
                s.access != ACCESS_READ,
                "beside needs a step whose agent only reads the work (access: read): one that changes it would change what is being checked".to_string(),
            ),
            (
                !s.acts(&Action::StartAgent) || !used,
                "beside needs a step that starts its agent (start_agent) and follows the word it reports (turn_end: [use_outcome])".to_string(),
            ),
            (
                s.beside.len() > 1,
                "beside names both checks: keep run_check or run_quick_check, and give the other one a step of its own".to_string(),
            ),
            (
                in_a_list.is_some_and(|name| name == beside),
                format!("the step has {beside} in a list and beside its agent: keep one of the two"),
            ),
            (
                in_a_list.is_some_and(|name| name != beside),
                format!("the step has {} in a list and {beside} beside its agent: give one of the two a step of its own", in_a_list.unwrap_or_default()),
            ),
            (
                s.on.iter().any(|(t, acts)| {
                    t == "turn_end" && acts.iter().any(|a| matches!(a, Action::RunCommand { .. }))
                }),
                format!("the {the} runs beside the agent here, so a run_command under turn_end would speak in the agent's place: give the command a step of its own"),
            ),
            (
                s.outcomes.iter().any(|(word, _)| word == fine),
                format!("the {the} runs beside the agent here, and where it {finds_nothing_wrong} the agent's own word is followed: leave out the outcome {fine}"),
            ),
            (
                !s.outcomes
                    .iter()
                    .any(|(word, _)| !words.contains(&word.as_str())),
                format!("the {the} runs beside the agent here, and the step has no outcome the agent can report ({wrong_word} and {not_run} are the check's own)"),
            ),
        ] {
            if lacks {
                wrong.push(of_step(s, why));
            }
        }
    }
}

/// The longest `stall_after` may be, in seconds: 30 days.
pub const MAX_STALL_SECS: i64 = 30 * 24 * 3600;

/// `45m`, `2h` or `3d` in seconds, from one minute to `MAX_STALL_SECS`; nothing for any other text.
pub fn stall_secs(text: &str) -> Option<i64> {
    let text = text.trim();
    let unit = text.chars().last()?;
    let per = match unit {
        'm' => 60,
        'h' => 3600,
        'd' => 24 * 3600,
        _ => return None,
    };
    let n = &text[..text.len() - 1];
    if n.is_empty() || !n.chars().all(|c| c.is_ascii_digit()) || n.len() > 6 {
        return None;
    }
    let secs = n.parse::<i64>().ok()? * per;
    (60..=MAX_STALL_SECS).contains(&secs).then_some(secs)
}
