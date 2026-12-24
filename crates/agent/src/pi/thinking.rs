//! How much the model on a server of the person's own thinks, as Pi is told it in its model list.
//!
//! Pi sends a level only for a model its list says can think (`reasoning`), hides the levels the list maps to null
//! (`thinkingLevelMap`), and puts what it sends into the request's `chat_template_kwargs` as the list says
//! (`compat.chatTemplateKwargs`): the server's chat template reads them there. So the list says exactly what the server
//! was found to take ([`Thinking`]), and nothing is sent that it would refuse.
//!
//! Once a model can think, Pi always has a level, its own default being "medium". A task where nobody chose one must
//! get what the server does by itself: the level that gives the same prompt as saying nothing ([`Thinking::default`])
//! is Pi's level then. Where no level is known to do that, Pi's level is "off" and the list says to send nothing at all
//! for it ([`Told::silent`]).

use serde_json::{json, Value};

/// Pi's own words for its levels, from none to the most.
pub const LEVELS: [&str; 7] = ["off", "minimal", "low", "medium", "high", "xhigh", "max"];
pub const OFF: &str = "off";
/// The level that stands for "on" where a model knows only on and off: Pi has no word for it. No effort is sent.
pub const ONLY_ON: &str = "medium";

/// The first Pi whose model list may say `chat-template` and `chatTemplateKwargs`: an older one refuses the whole list.
pub(super) const TOLD_SINCE: [u32; 3] = [0, 79, 9];
/// The first Pi with a level "max".
pub(super) const MAX_SINCE: [u32; 3] = [0, 80, 6];
/// The first pi-acp seen to offer the level as a config option, which a chosen or restored level is set by.
pub(super) const SET_SINCE: [u32; 3] = [0, 0, 33];

/// What a server's model takes: at least two levels, one of which may be "off".
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Thinking {
    /// It can be told not to think (`enable_thinking` false).
    pub off: bool,
    /// The effort it wants beside that, where its server lists a word for it ("none").
    pub off_word: Option<String>,
    /// The efforts it takes, in Pi's words, from the least. Empty for one that knows only on and off.
    pub efforts: Vec<&'static str>,
    /// The level that gives the same prompt as saying nothing does: what the server does by itself.
    pub default: Option<&'static str>,
}

impl Thinking {
    /// The levels to choose from, in Pi's words and order.
    pub fn levels(&self) -> Vec<&'static str> {
        let mut out = Vec::new();
        if self.off {
            out.push(OFF);
        }
        if self.efforts.is_empty() {
            out.push(ONLY_ON);
        } else {
            out.extend(&self.efforts);
        }
        out
    }

    /// A level's name for a person.
    pub fn name(&self, level: &str) -> String {
        match level {
            OFF => "Off",
            _ if self.efforts.is_empty() => "On",
            "xhigh" => "Extra high",
            _ => {
                let mut letters = level.chars();
                let first = letters.next().map(|c| c.to_ascii_uppercase());
                return first.into_iter().chain(letters).collect();
            }
        }
        .to_string()
    }

    /// The same for a Pi with no level "max". None when that leaves nothing to choose.
    pub fn without_max(mut self) -> Option<Thinking> {
        let had = !self.efforts.is_empty();
        self.efforts.retain(|e| *e != "max");
        if self.default == Some("max") {
            self.default = None;
        }
        // With no effort left, the levels would read as on and off, which was not what the server said.
        let left = !(had && self.efforts.is_empty()) && self.levels().len() > 1;
        left.then_some(self)
    }
}

/// What Pi is told for one turn: what the model takes, and the level the person chose of it, if any.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Told {
    pub thinking: Thinking,
    pub chosen: Option<&'static str>,
}

impl Told {
    /// A chosen level the model does not take is none.
    pub fn new(thinking: Thinking, chosen: &str) -> Told {
        let chosen = thinking.levels().into_iter().find(|l| *l == chosen);
        Told { thinking, chosen }
    }

    /// Nobody chose, and no level is known to do what the server does by itself: nothing is sent.
    pub fn silent(&self) -> bool {
        self.chosen.is_none() && self.thinking.default.is_none()
    }

    /// Pi's level for the turn.
    pub fn level(&self) -> &'static str {
        self.chosen.or(self.thinking.default).unwrap_or(OFF)
    }

    /// Put into the model's entry what Pi reads of its thinking.
    pub(super) fn put_in(&self, model: &mut Value) {
        let (it, silent) = (&self.thinking, self.silent());
        let levels = it.levels();
        let mut map = serde_json::Map::new();
        for level in LEVELS {
            let word = match level {
                // Pi leaves the effort out at "off" where the map has no word for it.
                OFF if silent => continue,
                OFF if it.off => match &it.off_word {
                    Some(word) => json!(word),
                    None => continue,
                },
                _ if levels.contains(&level) => json!(level),
                _ => Value::Null,
            };
            map.insert(level.into(), word);
        }
        let mut enabled = json!({"$var": "thinking.enabled"});
        let mut effort = json!({"$var": "thinking.effort"});
        if silent {
            enabled["omitWhenOff"] = json!(true);
        }
        if silent || it.off_word.is_none() {
            effort["omitWhenOff"] = json!(true);
        }
        let mut kwargs = json!({"enable_thinking": enabled});
        if !it.efforts.is_empty() {
            kwargs["reasoning_effort"] = effort;
        }
        model["reasoning"] = json!(true);
        model["thinkingLevelMap"] = Value::Object(map);
        // The system prompt keeps its role: Pi may send it as "developer" for a model that thinks, which most chat
        // templates do not know. Nor does it send the effort a second time in a field of its own.
        model["compat"] = json!({
            "supportsDeveloperRole": false,
            "supportsReasoningEffort": false,
            "thinkingFormat": "chat-template",
            "chatTemplateKwargs": kwargs,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(off: bool, efforts: &[&'static str], default: Option<&'static str>) -> Thinking {
        Thinking {
            off,
            off_word: None,
            efforts: efforts.to_vec(),
            default,
        }
    }

    fn entry(thinking: Thinking, chosen: &str) -> Value {
        let mut model = json!({"id": "m"});
        Told::new(thinking, chosen).put_in(&mut model);
        model
    }

    #[test]
    fn only_the_levels_a_server_takes_are_shown_and_sent() {
        let it = with(true, &["low", "high", "xhigh"], Some("low"));
        let told = Told::new(it.clone(), "");
        assert_eq!((told.level(), told.silent()), ("low", false));
        assert_eq!(
            entry(it, ""),
            json!({"id": "m", "reasoning": true,
                "thinkingLevelMap": {"minimal": null, "low": "low", "medium": null, "high": "high",
                    "xhigh": "xhigh", "max": null},
                "compat": {"supportsDeveloperRole": false, "supportsReasoningEffort": false,
                    "thinkingFormat": "chat-template",
                    "chatTemplateKwargs": {"enable_thinking": {"$var": "thinking.enabled"},
                        "reasoning_effort": {"$var": "thinking.effort", "omitWhenOff": true}}}})
        );
        // One that can't be told to stop thinking has no "off".
        let model = entry(with(false, &["low", "high"], Some("low")), "");
        assert_eq!(model["thinkingLevelMap"]["off"], Value::Null);
        assert!(model["thinkingLevelMap"].get("off").is_some());
    }

    #[test]
    fn a_model_with_on_and_off_alone_is_sent_no_effort() {
        let it = with(true, &[], Some(ONLY_ON));
        assert_eq!(it.levels(), ["off", "medium"]);
        assert_eq!(
            (it.name("off"), it.name("medium")),
            ("Off".into(), "On".into())
        );
        let kwargs = &entry(it, "off")["compat"]["chatTemplateKwargs"];
        assert_eq!(
            *kwargs,
            json!({"enable_thinking": {"$var": "thinking.enabled"}})
        );
    }

    #[test]
    fn a_server_with_a_word_for_off_is_sent_it() {
        let it = Thinking {
            off_word: Some("none".into()),
            ..with(true, &["low", "high"], Some("high"))
        };
        let model = entry(it, "");
        assert_eq!(model["thinkingLevelMap"]["off"], "none");
        let effort = &model["compat"]["chatTemplateKwargs"]["reasoning_effort"];
        assert_eq!(*effort, json!({"$var": "thinking.effort"}));
    }

    #[test]
    fn with_no_known_default_nothing_is_sent_until_somebody_chooses() {
        for off in [true, false] {
            let it = with(off, &["low", "high"], None);
            let told = Told::new(it.clone(), "");
            assert_eq!((told.level(), told.silent()), ("off", true));
            let model = entry(it.clone(), "");
            assert!(model["thinkingLevelMap"].get("off").is_none());
            let kwargs = model["compat"]["chatTemplateKwargs"].as_object().unwrap();
            assert!(kwargs.values().all(|v| v["omitWhenOff"] == true));
            // Chosen, it is sent as it is; a level the model does not take is no choice.
            assert!(!Told::new(it.clone(), "low").silent());
            assert!(Told::new(it, "xhigh").silent());
        }
        let model = entry(with(true, &["low", "high"], None), "off");
        let enabled = &model["compat"]["chatTemplateKwargs"]["enable_thinking"];
        assert_eq!(*enabled, json!({"$var": "thinking.enabled"}), "off is said");
    }

    #[test]
    fn a_pi_without_max_is_not_told_of_it() {
        let it = with(false, &["low", "high", "max"], Some("max"));
        let left = it.without_max().unwrap();
        assert_eq!((left.levels(), left.default), (vec!["low", "high"], None));
        assert_eq!(with(true, &["max"], None).without_max(), None);
        assert_eq!(with(false, &["high", "max"], None).without_max(), None);
        assert_eq!(with(true, &["high"], None).name("xhigh"), "Extra high");
    }
}
