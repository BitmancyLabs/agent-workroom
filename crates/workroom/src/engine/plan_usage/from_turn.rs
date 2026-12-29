//! How much of an account's plan is used, as the messages of a running turn say it: newer than what its program said
//! when it was last asked.
//!
//! A turn's program runs in the task's sandbox, where its agent could make it say anything. So these numbers never take
//! the place of the ones a program gave outside it (`kept.rs`), and they are only shown: the part of a plan the person
//! keeps (`kept_for_me.rs`) does not see them, and no program is asked because of them. For that the event that tells
//! an open page holds the numbers: a page that read the list again would have a program asked. They stand beside the
//! others in `usage.from_turn`, with their time, while they are the newer ones. Only known windows are taken, with a
//! share and a reset time that such a window can have (`claude::in_turn`), and no words of the message.

use super::*;

/// The account a turn runs as, and how often the accounts' numbers were void when it began.
pub(in crate::engine) type PlanOf = (String, u64);

/// What the turns of an account said last: when, and the quotas.
pub(in crate::engine) type Said = (i64, Vec<Value>);

impl Engine {
    /// Whose plan the numbers in a turn's messages are of; none for a model server of the person's own.
    pub(in crate::engine) fn plan_of_turn(&self, ctx: &TurnCtx) -> Option<PlanOf> {
        (ctx.kind == AgentKind::Claude && !ctx.own_server)
            .then(|| (self.agent_id(ctx.task_id), self.plans_void()))
    }

    /// A turn's program said how much is used (`rate_limit_event`). The page is told when that changed.
    pub(in crate::engine) fn plan_in_turn(&self, of: &PlanOf, message: &Value) {
        let (account, void) = of;
        let now = crate::clock::clock();
        let quotas = claude::in_turn(message, now);
        let said = json!({"at": now, "quotas": quotas});
        if quotas.is_empty() || !self.turn_said(account, *void, (now, quotas)) {
            return;
        }
        // Under `agent` the account's id keeps the event from the pages of organizations that may not use it. It is not
        // stored: a page that opens later reads the list.
        self.emit_passing(
            0,
            "plan_numbers",
            json!({"agent": account, "from_turn": said}),
        );
    }

    /// Puts what an account's turns said last beside its `usage`, when that is newer than the program's own answer.
    pub(in crate::engine) fn add_from_turn(
        &self,
        account: &str,
        status: &Value,
        usage: &mut Value,
    ) {
        if status["signed_in"] != true {
            return;
        }
        let Some((at, mut quotas)) = self.said_in_turn(account) else {
            return;
        };
        let now = crate::clock::clock();
        quotas.retain(|q| !kept::started_again(q, at, now));
        if !quotas.is_empty() && usage["given"].as_i64().is_none_or(|given| at >= given) {
            usage["from_turn"] = json!({"at": at, "quotas": quotas});
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_turns_numbers_stand_beside_the_programs_and_hold_nothing() {
        let dir = testdir::TestDir::new("wr", "plan-from-turn");
        let e = crate::engine::tests::engine_in(&dir, "keep_for_me = \"claude=20\"\n");
        let yes = json!({"signed_in": true});
        let now = crate::clock::clock();
        let says = |used: f64| {
            json!({"rate_limit_info": {"status": "allowed", "unifiedWindows":
                {"seven_day": {"utilization": used, "resetsAt": now + 3600}}}})
        };
        let shown = |status: &Value, given: Option<i64>| {
            let mut usage =
                json!({"quotas": [{"name": "Weekly limit", "used_percent": 85.0}], "given": given});
            let before = usage["quotas"].clone();
            e.add_from_turn("claude", status, &mut usage);
            assert_eq!(usage["quotas"], before, "the program's own stay");
            usage["from_turn"]["quotas"][0]["used_percent"].as_f64()
        };
        let resets = jiff::Timestamp::from_second(now + 3600)
            .unwrap()
            .to_string();
        let of = e.plan_of_turn(&TurnCtx::for_tests()).unwrap();
        assert_eq!(of.0, "claude");

        // Past the kept part by the turn's word: shown, and no turn is held for it.
        let page = e.subscribe();
        e.plan_in_turn(&of, &says(0.99));
        let (id, line) = page.try_recv().expect("the open page is told");
        let data = serde_json::from_str::<Value>(&line).unwrap()["data"].clone();
        assert_eq!((id, &data["agent"]), (0, &json!("claude")), "not stored");
        assert_eq!(data["from_turn"]["quotas"][0]["used_percent"], 99.0);
        assert_eq!(shown(&yes, Some(now - 60)), Some(99.0));
        assert!(e.kept_back("claude", "opus").is_none());
        // Below it by the turn's word: what the program said still holds.
        let told =
            json!({"quotas": [{"name": "Weekly limit", "used_percent": 85.0, "resets": resets}]});
        e.plan_told("claude", &yes, &told, e.plans_void());
        e.plan_in_turn(&of, &says(0.01));
        assert_eq!(shown(&yes, None), Some(1.0));
        assert!(e.kept_back("claude", "opus").is_some());

        // Not beside a newer answer, nor for an account that is signed out.
        assert_eq!(shown(&yes, Some(now + 60)), None);
        assert_eq!(shown(&json!({"signed_in": false}), None), None);
        // A new sign-in takes them away, and a turn from before it says nothing of the new one.
        e.plan_void("claude");
        assert_eq!(shown(&yes, None), None);
        e.plan_in_turn(&of, &says(0.5));
        assert_eq!(shown(&yes, None), None);
        // Nor does one on a model server of the person's own.
        let own = TurnCtx {
            own_server: true,
            ..TurnCtx::for_tests()
        };
        assert!(e.plan_of_turn(&own).is_none());
    }
}
