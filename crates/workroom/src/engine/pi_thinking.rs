//! How much the model thinks for a turn of Pi's: what Pi is told of it, what the person is offered, and why there is
//! nothing to choose where there is not.
//!
//! Area: Accounts and agents.
//!
//! The model server says which levels its model takes (`model_server/thinking.rs`), Workroom writes them into Pi's model
//! list ([`agent::pi::thinking`]), and Pi says back what it offers. The person is offered what stands in both. A
//! launcher of the person's that brings a provider of its own does not read the list: it is offered as it says itself,
//! and nothing is set in it that nobody chose.
//!
//! A level goes to Pi in two ways. Its settings hold the one it starts a conversation with. One that is loaded again
//! takes up the level it was last at, so the level of the turn is also set through the adapter before the prompt,
//! whether somebody chose it or it is the one that does what the server does by itself.

use agent::pi::thinking::{Thinking, Told, LEVELS};
use agent::pi::PROVIDER;

use super::model_server::Thinks;
use super::*;

const NOT_ASKED: &str = "No choice of how much it thinks: the model server can't be asked.";
const ALWAYS: &str = "No choice of how much it thinks: this model always thinks the same.";
const OLD_PI: &str =
    "No choice of how much it thinks: Workroom finds no Pi 0.79.9 or newer with pi-acp 0.0.33 or newer.";
const NOT_OFFERED: &str = "No choice of how much it thinks: Pi offers none.";
const OWN_PROVIDER: &str =
    "No choice of how much it thinks: your launcher brings its own model provider, and that offers none.";

/// What is known for one turn of Pi's.
pub(super) struct PiThinks {
    /// What the server's model takes.
    found: Thinks,
    /// What this Pi's model list says of it: none for a Pi that is too old for it, too.
    pub told: Option<Told>,
    /// The launcher is Pi's own program, which reads the list.
    pub is_pi: bool,
    /// The level the task names, or "".
    asked_for: String,
    model: String,
}

impl PiThinks {
    /// For an account of Pi's, with the level its task names. The server is asked unless it was asked lately, which takes at
    /// most a few seconds: call it outside every lock.
    pub fn of(agent: &AgentEntry, asked_for: &str) -> Option<PiThinks> {
        let (install, server) = (agent.pi.as_ref()?, agent.server.as_ref()?);
        let found = model_server::thinking_lately(server);
        let taken = match &found {
            Thinks::Levels(found) => install.takes(found.clone()),
            _ => None,
        };
        Some(PiThinks {
            told: taken.map(|taken| Told::new(taken, asked_for)),
            is_pi: install.is_pi(),
            asked_for: asked_for.to_string(),
            model: server.model.clone(),
            found,
        })
    }

    /// What a launcher that may bring its own provider is told in a variable: whatever Pi it starts, since it reads the
    /// entry itself.
    pub fn told_launcher(&self) -> Option<Told> {
        match &self.found {
            Thinks::Levels(found) => Some(Told::new(found.clone(), &self.asked_for)),
            _ => None,
        }
    }

    /// The level in Pi's settings. A launcher of the person's gets none: a provider of its own would take it for its own
    /// model.
    pub fn settings_level(&self) -> Option<&'static str> {
        self.told.as_ref().filter(|_| self.is_pi).map(Told::level)
    }

    /// Whether the conversation runs on the model of Workroom's list, as the program says.
    fn reads_list(&self, offer: &Value) -> bool {
        self.is_pi || offer["model_now"] == format!("{PROVIDER}/{}", self.model)
    }

    /// The level to set before the prompt, of what the program says it offers; "" for none.
    pub fn level(&self, offer: &Value) -> &str {
        match &self.told {
            Some(told) if self.reads_list(offer) => told.level(),
            _ => &self.asked_for,
        }
    }

    /// What the person is told when the level the task names is left out of the turn.
    pub fn left_out(&self, offer: &Value) -> Option<String> {
        let taken = match self.reads_list(offer) {
            true => self.told.as_ref().is_some_and(|t| t.chosen.is_some()),
            false => values(offer).any(|v| v == self.asked_for),
        };
        if self.asked_for.is_empty() || taken {
            return None;
        }
        let why = match (&self.found, self.reads_list(offer)) {
            (Thinks::Unknown, true) => "the model server could not be asked whether it takes it",
            (Thinks::Levels(found), true) if found.levels().contains(&self.asked_for.as_str()) => {
                "this Pi can't be told it"
            }
            (_, true) => "the model server does not take it for the model it serves now",
            (_, false) => "the agent does not offer it",
        };
        let mut offered = offer.clone();
        self.pin(&mut offered);
        let next = match (&self.found, offered["efforts"].as_array()) {
            // The next turn asks the server again.
            (Thinks::Unknown, _) if self.reads_list(offer) => "",
            (_, Some(others)) if !others.is_empty() => {
                " You can choose another under “Thinking”, for the task or for its agent."
            }
            // The menu still lets a level go that was chosen earlier.
            _ => " There is no other level to choose here. Choose the default under “Thinking”, for the task or for its agent, and this is not said again.",
        };
        Some(format!(
            "This turn runs without the thinking level {}: {why}. The model thinks as much as it does by itself.{next}",
            self.asked_for
        ))
    }

    /// Cut what the program says it offers to what the server takes, with names for a person; or none, and why.
    pub fn pin(&self, offer: &mut Value) {
        let said: Vec<Value> = offer["efforts"].as_array().cloned().unwrap_or_default();
        let (efforts, none) = match (&self.told, self.reads_list(offer)) {
            (Some(told), true) => {
                let offered = named(&told.thinking);
                let both = |e: &Value| said.iter().any(|s| s["value"] == e["value"]);
                (offered.into_iter().filter(both).collect(), NOT_OFFERED)
            }
            (None, true) => (Vec::new(), self.why_none()),
            // pi-acp names each "Thinking: high", under a menu that says "Thinking" already.
            (_, false) => (said.into_iter().map(short_name).collect(), OWN_PROVIDER),
        };
        put_levels(offer, efforts, none);
    }

    /// What is offered before Pi has run: for Pi's own program, what it will be told. None for a launcher of the person's,
    /// which is only offered as it says itself.
    pub fn before_a_turn(&self, offer: &mut Value) {
        if !self.is_pi {
            return;
        }
        let efforts = self.told.as_ref().map(|told| named(&told.thinking));
        put_levels(offer, efforts.unwrap_or_default(), self.why_none());
    }

    /// Why nothing is told to Pi.
    fn why_none(&self) -> &'static str {
        match self.found {
            Thinks::Unknown => NOT_ASKED,
            Thinks::Always => ALWAYS,
            Thinks::Levels(_) => OLD_PI,
        }
    }
}

/// pi-acp says a conversation's thinking level as its mode too, so a level that is set comes back as a mode the agent
/// changed to. It is no mode: Pi has none.
pub(super) fn is_level(kind: AgentKind, mode: &str) -> bool {
    kind == AgentKind::Pi && LEVELS.contains(&mode)
}

fn values(offer: &Value) -> impl Iterator<Item = &str> {
    let list = offer["efforts"].as_array().into_iter().flatten();
    list.filter_map(|e| e["value"].as_str())
}

fn named(it: &Thinking) -> Vec<Value> {
    let one = |level: &&str| json!({"value": level, "name": it.name(level)});
    it.levels().iter().map(one).collect()
}

fn short_name(mut effort: Value) -> Value {
    let short = effort["name"]
        .as_str()
        .and_then(|n| n.strip_prefix("Thinking: "))
        .map(str::to_string);
    if let Some(short) = short {
        effort["name"] = json!(short);
    }
    effort
}

/// A list of one level is no choice: none is offered then, and why is said in its place.
fn put_levels(offer: &mut Value, efforts: Vec<Value>, why_none: &str) {
    let choice = efforts.len() > 1;
    offer["efforts"] = json!(if choice { efforts } else { Vec::new() });
    offer["effort_why"] = json!(if choice { "" } else { why_none });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn thinks(found: Thinks, told: bool, is_pi: bool, asked_for: &str) -> PiThinks {
        let taken = match &found {
            Thinks::Levels(it) if told => Some(Told::new(it.clone(), asked_for)),
            _ => None,
        };
        PiThinks {
            found,
            told: taken,
            is_pi,
            asked_for: asked_for.into(),
            model: "qwen-4".into(),
        }
    }

    fn low_and_high(default: Option<&'static str>) -> Thinks {
        Thinks::Levels(Thinking {
            off: true,
            efforts: vec!["low", "high"],
            default,
            ..Default::default()
        })
    }

    /// As pi-acp says it, on this model.
    fn said(model: &str, levels: &[&str]) -> Value {
        let list: Vec<Value> = levels
            .iter()
            .map(|l| json!({"value": l, "name": format!("Thinking: {l}")}))
            .collect();
        json!({"model_now": model, "efforts": list, "effort_now": levels[0]})
    }

    const OURS: &str = "workroom/qwen-4";

    #[test]
    fn what_the_server_takes_and_pi_offers_is_offered_by_name() {
        let it = thinks(low_and_high(Some("low")), true, true, "");
        let mut offer = said(OURS, &["off", "minimal", "low", "medium", "high"]);
        assert_eq!((it.level(&offer), it.left_out(&offer)), ("low", None));
        it.pin(&mut offer);
        assert_eq!(
            offer["efforts"],
            json!([{"value": "off", "name": "Off"}, {"value": "low", "name": "Low"},
                {"value": "high", "name": "High"}])
        );
        assert_eq!(offer["effort_why"], "");
        let mut before = json!({});
        it.before_a_turn(&mut before);
        assert_eq!(before["efforts"], offer["efforts"]);
    }

    #[test]
    fn a_list_of_one_is_not_offered_and_why_is_said() {
        for (found, told, why) in [
            (Thinks::Unknown, true, NOT_ASKED),
            (Thinks::Always, true, ALWAYS),
            (low_and_high(None), false, OLD_PI),
            (low_and_high(None), true, NOT_OFFERED),
        ] {
            let mut offer = said(OURS, &["off"]);
            thinks(found, told, true, "").pin(&mut offer);
            assert_eq!(
                (&offer["efforts"], &offer["effort_why"]),
                (&json!([]), &json!(why))
            );
        }
    }

    #[test]
    fn a_launchers_own_provider_is_offered_as_it_says_and_set_to_nothing() {
        let it = thinks(low_and_high(Some("low")), true, false, "");
        let mut offer = said("mine/qwen-4", &["low", "medium"]);
        assert_eq!(it.level(&offer), "");
        assert_eq!(it.settings_level(), None);
        it.pin(&mut offer);
        assert_eq!(
            offer["efforts"],
            json!([{"value": "low", "name": "low"}, {"value": "medium", "name": "medium"}])
        );
        let mut one = said("mine/qwen-4", &["off"]);
        it.pin(&mut one);
        assert_eq!(
            (&one["efforts"], &one["effort_why"]),
            (&json!([]), &json!(OWN_PROVIDER))
        );
        let mut before = json!({});
        it.before_a_turn(&mut before);
        assert_eq!(before, json!({}));
        // The same launcher on Workroom's list goes by it.
        assert_eq!(it.level(&said(OURS, &["off", "low", "high"])), "low");
    }

    #[test]
    fn a_level_the_server_does_not_take_any_more_is_left_out_and_said() {
        let offer = said(OURS, &["off", "low", "high"]);
        let it = thinks(low_and_high(Some("low")), true, true, "xhigh");
        assert_eq!(it.level(&offer), "low");
        let told = it.left_out(&offer).unwrap();
        assert!(told.contains("level xhigh: the model server does not take it"));
        assert!(told.contains("choose another under “Thinking”"), "{told}");
        assert_eq!(
            thinks(low_and_high(None), true, true, "high").left_out(&offer),
            None
        );
        let unknown = thinks(Thinks::Unknown, false, true, "high").left_out(&offer);
        let unknown = unknown.unwrap();
        assert!(unknown.contains("could not be asked") && !unknown.contains("choose"));
        // Nobody is sent to a menu that is empty.
        let own = said("mine/m", &["off"]);
        let told = thinks(Thinks::Always, false, false, "high").left_out(&own);
        let told = told.unwrap();
        assert!(told.contains("no other level to choose here. Choose the default"));
        // A launcher with a provider of its own offers its own levels, whether or not the server could be asked.
        let own = said("mine/m", &["off", "low"]);
        let told = thinks(Thinks::Unknown, false, false, "high").left_out(&own);
        assert!(told
            .unwrap()
            .contains("You can choose another under “Thinking”"));
    }

    #[test]
    fn a_level_is_no_mode_of_pis_and_no_other_agents_mode_is_a_level() {
        assert!(is_level(AgentKind::Pi, "high"));
        assert!(!is_level(AgentKind::Pi, "yolo"));
        assert!(!is_level(AgentKind::Copilot, "high"));
    }
}
