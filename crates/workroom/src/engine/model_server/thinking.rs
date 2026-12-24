//! How much the model of a server can think: which levels it takes, asked without loading a model and without having an
//! answer written.
//!
//! A level goes to a model in `chat_template_kwargs`, and the model's chat template turns it into words of the prompt. So
//! a level is real when the prompt it gives is one of its own, and a server that puts a prompt together on request can
//! be asked for that:
//!
//! - llama.cpp says in `GET /props` what its template knows (`chat_template_caps.reasoning_effort_levels`; an older one
//!   says nothing there), and gives the prompt itself (`POST /apply-template`). That request would wake a sleeping model,
//!   which loads it: it is only sent to one that says it is awake.
//! - vLLM gives the prompt's tokens (`POST /tokenize` with messages), and refuses a level its model does not know with a
//!   400. The tokens are compared, not their number, which is often the same for two levels. Only a server whose list of
//!   models gives this model's size is asked, since it has loaded the model it lists so; a server in front of others
//!   could load one to answer.
//!
//! What was found is kept with the rest of what is known of a server ([`KNOWN`]), and asked for only where an agent
//! program can be told it (Pi). The levels are in Pi's words ([`LEVELS`]), which are also the words the servers use.

use agent::pi::thinking::{Thinking, LEVELS, OFF, ONLY_ON};

use super::*;

/// What is known of how much a server's model thinks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::engine) enum Thinks {
    /// The server can't be asked, or gave no whole answer.
    Unknown,
    /// Nothing that can be said changes the prompt.
    Always,
    Levels(Thinking),
}

/// An effort no template knows: what one does with it tells whether it reads the word at all.
const MADE_UP: &str = "workroom-no-such-level";
/// The efforts offered where a template writes any word it is given into its prompt.
const USUAL: [&str; 3] = ["low", "medium", "high"];

/// What the server says of its model's thinking, asked of it unless it was asked lately. The questions take at most a few
/// seconds; call it outside every lock.
///
/// A server that reads long conversations for several agents may answer late, or only some of the questions. While it says
/// the same of itself, what was last found still counts then: else a level would come and go with how busy it is.
pub(in crate::engine) fn thinking_lately(server: &ModelServer) -> Thinks {
    let last_found = || {
        let known = lock(&KNOWN);
        let found = known
            .get(&kept_as(server))
            .and_then(|kept| kept.found.as_ref());
        found.map_or(Thinks::Unknown, |(_, thinks)| thinks.clone())
    };
    let Some(said) = props_lately(server) else {
        return last_found();
    };
    if let Some(known) = known_thinking(server) {
        return known;
    }
    let Some((said, silent)) = just_now(server, said) else {
        return last_found();
    };
    let (now, whole) = ask(server, &said, !silent);
    let mut known = lock(&KNOWN);
    // Gone when a person had the server asked anew meanwhile.
    let Some(kept) = known.get_mut(&kept_as(server)) else {
        return now;
    };
    let last = kept.found.as_ref().filter(|_| !whole);
    let last = last.filter(|(of, _)| same_model(of, &said));
    let thinks = last.map_or_else(|| now.clone(), |(_, thinks)| thinks.clone());
    // Kept with the answer it was asked beside: a newer one may tell of another model.
    if kept.said.as_ref().is_some_and(|it| Arc::ptr_eq(it, &said)) {
        kept.thinks = Some(Thought {
            at: Instant::now(),
            ask_soon: silent || now == Thinks::Unknown || now != thinks,
            thinks: thinks.clone(),
        });
        if thinks != Thinks::Unknown {
            kept.found = Some((said, thinks.clone()));
        }
    }
    thinks
}

/// An answer of llama.cpp's server this old no longer says whether its model sleeps.
const JUST_NOW: Duration = Duration::from_secs(5);

/// What a llama.cpp server says of itself right now, asked again unless it was only just asked: its model may have fallen
/// asleep since, and a request for a prompt would load it. Any other server's answer is given back as it is. With
/// whether it said nothing now: what it said before is kept then, since it tells more than how much the model thinks,
/// and it is asked for no prompt. None when it says that another program or model is there.
fn just_now(server: &ModelServer, said: Arc<Value>) -> Option<(Arc<Value>, bool)> {
    let recent = lock(&KNOWN).get(&kept_as(server)).is_some_and(|kept| {
        let same = kept.said.as_ref().is_some_and(|it| Arc::ptr_eq(it, &said));
        same && kept.at.elapsed() < JUST_NOW
    });
    if recent || said.get("chat_template").is_none() {
        return Some((said, false));
    }
    let asked = Instant::now();
    match server_props(server) {
        Err(Nothing::Now) => Some((said, true)),
        answer => keep_newer(server, asked, answer).map(|said| (said, false)),
    }
}

/// What counts of a model's thinking since it was asked for.
pub(super) struct Thought {
    at: Instant,
    thinks: Thinks,
    /// The questions got no whole answer: the server may only have been busy, and is asked again after a minute.
    ask_soon: bool,
}

/// Whether two answers of a server's tell of one model, as far as its thinking goes: the same template with the same
/// abilities (llama.cpp), and the same size (vLLM).
pub(super) fn same_model(one: &Value, other: &Value) -> bool {
    ["chat_template", "chat_template_caps", MAX_MODEL_LEN]
        .iter()
        .all(|part| one.get(part) == other.get(part))
}

/// What the server said last of its model's thinking, when it was asked lately; nothing is asked.
fn known_thinking(server: &ModelServer) -> Option<Thinks> {
    let known = lock(&KNOWN);
    let kept = known.get(&kept_as(server)).filter(|kept| fresh(kept))?;
    let thought = kept.thinks.as_ref()?;
    let counts = !thought.ask_soon || thought.at.elapsed() < NO_ANSWER_KEPT;
    counts.then(|| thought.thinks.clone())
}

/// What came of asking for one prompt.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Prompt {
    /// The prompt, as its text or its tokens.
    Is(String),
    Refused,
}

/// How a server is asked for a prompt.
#[derive(Clone, Copy)]
enum Way {
    ApplyTemplate,
    Tokenize,
}

/// Asks one server for prompts, all of them until one time. None when an answer is missing or says something else.
struct Prompts<'a> {
    server: &'a ModelServer,
    password: Option<Password>,
    way: Way,
    until: Instant,
}

impl Prompts<'_> {
    /// The prompt with these `chat_template_kwargs`, or with none of them.
    fn with(&self, kwargs: Option<Value>) -> Option<Prompt> {
        let mut sent = json!({
            "model": self.server.model,
            "messages": [{"role": "user", "content": "hi"}],
            "add_generation_prompt": true,
        });
        if let Some(kwargs) = kwargs {
            sent["chat_template_kwargs"] = kwargs;
        }
        let (path, field) = match self.way {
            // A router loads the model a request names, unless it is told not to.
            Way::ApplyTemplate => ("/apply-template?autoload=false", "prompt"),
            Way::Tokenize => ("/tokenize", "tokens"),
        };
        let password = self.password.as_ref();
        let conn = connect(self.server, password, self.until).ok()?;
        let place = self.server.place();
        let whole_of = |status| status == 200;
        let answer = ask_on(
            conn,
            password,
            &place,
            path,
            Some(&sent),
            self.until,
            None,
            whole_of,
        )
        .ok()?;
        match answer.status {
            200 if !answer.cut => {
                let said = json_in(&answer.text)?;
                let said = said.get(field).filter(|p| p.is_string() || p.is_array())?;
                Some(Prompt::Is(said.to_string()))
            }
            400 | 422 => Some(Prompt::Refused),
            _ => None,
        }
    }

    fn off(&self) -> Option<Prompt> {
        self.with(Some(json!({"enable_thinking": false})))
    }

    fn on(&self) -> Option<Prompt> {
        self.with(Some(json!({"enable_thinking": true})))
    }

    /// As Pi sends an effort ([`agent::pi::thinking`]): what is asked for here is what a turn will send.
    fn effort(&self, word: &str) -> Option<Prompt> {
        self.with(Some(
            json!({"enable_thinking": true, "reasoning_effort": word}),
        ))
    }
}

/// What the server's answers say, and whether all of its prompts were there to tell from. llama.cpp's is asked for them
/// only when it `answers` now.
fn ask(server: &ModelServer, said: &Value, answers: bool) -> (Thinks, bool) {
    let Ok(password) = Password::kept(server) else {
        return (Thinks::Unknown, false);
    };
    let prompts = |way| Prompts {
        server,
        password,
        way,
        until: Instant::now() + SERVER_TIME,
    };
    if let Some(template) = said["chat_template"].as_str() {
        let awake = answers && said["is_sleeping"].as_bool() != Some(true);
        let listed = said["chat_template_caps"]["reasoning_effort_levels"]
            .as_array()
            .map(|list| list.iter().filter_map(Value::as_str).collect::<Vec<_>>());
        let prompts = awake.then(|| prompts(Way::ApplyTemplate));
        return of_llama(template, listed, prompts.as_ref());
    }
    if said.get(MAX_MODEL_LEN).is_some() {
        let found = by_prompts(&prompts(Way::Tokenize), true);
        return found.map_or((Thinks::Unknown, false), |found| (found, true));
    }
    (Thinks::Unknown, false)
}

/// llama.cpp's server: its list of levels is taken as it is, and its prompts, where they can be had, say which level is
/// the one it uses by itself. With whether they could be had.
fn of_llama(
    template: &str,
    listed: Option<Vec<&str>>,
    prompts: Option<&Prompts>,
) -> (Thinks, bool) {
    let switch = template.contains("enable_thinking");
    let words = listed.clone().unwrap_or_default();
    let efforts = in_order(|level| words.contains(&level));
    if efforts.is_empty() {
        // An older server, which lists nothing, may know levels all the same.
        if let Some(found) = prompts.and_then(|p| by_prompts(p, listed.is_none())) {
            return (found, true);
        }
        let by_template = match switch {
            true => of(true, None, Vec::new(), None),
            // Its template reads an effort, and which ones is not known.
            false if listed.is_none() && template.contains("reasoning_effort") => Thinks::Unknown,
            false => Thinks::Always,
        };
        return (by_template, false);
    }
    let off_word = words.contains(&"none").then(|| "none".to_string());
    let found = prompts.and_then(|p| {
        let plain = p.with(None)?;
        let off = match &off_word {
            Some(word) => p.with(Some(
                json!({"enable_thinking": false, "reasoning_effort": word}),
            ))?,
            None => p.off()?,
        };
        let on = p.on()?;
        let each = each(p, &efforts)?;
        same_again(p, &plain)?;
        Some((plain, off, on, each))
    });
    let Some((plain, off, on, each)) = found else {
        let off = switch || off_word.is_some();
        return (of(off, off_word, efforts, None), false);
    };
    let taken: Vec<_> = each
        .into_iter()
        .filter(|(_, prompt)| *prompt != Prompt::Refused)
        .collect();
    if taken.is_empty() {
        return (Thinks::Always, true);
    }
    let off_is_real = off_is_real(&off, &on, &taken);
    let found = levels(&plain, off_is_real.then_some(&off), off_word, taken);
    (found, true)
}

/// What the prompts of a server say when it lists no levels: the ones that give a prompt of their own. Of one that says
/// itself that it has no efforts, only on and off are asked for. None when an answer is missing.
fn by_prompts(p: &Prompts, efforts_too: bool) -> Option<Thinks> {
    let plain = p.with(None)?;
    if plain == Prompt::Refused {
        return None;
    }
    let (off, on) = (p.off()?, p.on()?);
    let mut taken = Vec::new();
    if efforts_too {
        let made_up = p.effort(MADE_UP)?;
        // A template that writes any word into its prompt gives each a prompt of its own, also one its model was never
        // taught: a difference then proves nothing. Only the three efforts nearly every model with levels knows are
        // offered there, as far as nothing refuses them.
        let echoes = !matches!(&made_up, Prompt::Refused) && made_up != on;
        let words = match echoes {
            true => USUAL.to_vec(),
            false => in_order(|level| level != OFF),
        };
        for (word, prompt) in each(p, &words)? {
            // What a word nobody knows gives as well is no level, nor is another name for "off", where that is one.
            let is_off = prompt == off && off != on;
            if prompt == Prompt::Refused || prompt == made_up || is_off {
                continue;
            }
            // Two names for one prompt: the higher one stays.
            taken.retain(|(_, had)| *had != prompt);
            taken.push((word, prompt));
        }
    }
    same_again(p, &plain)?;
    let off_is_real = off_is_real(&off, &on, &taken);
    if matches!(&taken[..], [(_, only)] if *only == on) {
        // One effort alone that does what "on" does is no more than "on".
        taken.clear();
    }
    if taken.is_empty() {
        if on == Prompt::Refused {
            return Some(Thinks::Always);
        }
        // On and off, sent with no effort.
        taken.push((ONLY_ON, on));
        let found = levels(&plain, off_is_real.then_some(&off), None, taken);
        return Some(match found {
            Thinks::Levels(found) => Thinks::Levels(Thinking {
                efforts: Vec::new(),
                ..found
            }),
            other => other,
        });
    }
    Some(levels(&plain, off_is_real.then_some(&off), None, taken))
}

/// "Off" is a level when it gives a prompt that neither "on" nor any effort gives.
fn off_is_real(off: &Prompt, on: &Prompt, taken: &[(&str, Prompt)]) -> bool {
    *off != Prompt::Refused && off != on && taken.iter().all(|(_, prompt)| prompt != off)
}

/// The levels found, with the one whose prompt is the one of saying nothing.
fn levels(
    plain: &Prompt,
    off: Option<&Prompt>,
    off_word: Option<String>,
    taken: Vec<(&'static str, Prompt)>,
) -> Thinks {
    let default = match off == Some(plain) {
        true => Some(OFF),
        false => taken
            .iter()
            .find(|(_, p)| p == plain)
            .map(|(word, _)| *word),
    };
    let efforts = taken.into_iter().map(|(word, _)| word).collect();
    let off_word = off_word.filter(|_| off.is_some());
    of(off.is_some(), off_word, efforts, default)
}

/// One level alone is no choice.
fn of(
    off: bool,
    off_word: Option<String>,
    efforts: Vec<&'static str>,
    default: Option<&'static str>,
) -> Thinks {
    let found = Thinking {
        off,
        off_word,
        efforts,
        default,
    };
    match found.levels().len() > 1 {
        true => Thinks::Levels(found),
        false => Thinks::Always,
    }
}

fn in_order(take: impl Fn(&str) -> bool) -> Vec<&'static str> {
    LEVELS
        .into_iter()
        .filter(|level| *level != OFF && take(level))
        .collect()
}

fn each(p: &Prompts, words: &[&'static str]) -> Option<Vec<(&'static str, Prompt)>> {
    words
        .iter()
        .map(|word| Some((*word, p.effort(word)?)))
        .collect()
}

/// The prompt of saying nothing, once more: a template that writes the time into its prompt gives another each time, and
/// comparing them says nothing.
fn same_again(p: &Prompts, plain: &Prompt) -> Option<()> {
    (p.with(None)? == *plain).then_some(())
}

#[cfg(test)]
mod tests;
