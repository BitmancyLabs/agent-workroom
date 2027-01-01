//! "Always allow" answers given for a project that hold for some days (`rules.project_allow_days`): on the clock
//! thread, each one whose days are over is taken out, with a `project.rule_lapsed` entry in the record, and the
//! agent's next request it covered asks the person again. One the person gave before the setting was set holds
//! until taken back, as it was given.

use super::*;

impl Engine {
    /// Take out the project "always allow" answers whose end is `now` or before.
    pub(super) fn lapse_tick(&self, now: i64) {
        self.take_back_rest();
        let rows = self
            .db(|c| {
                db::rows(
                    c,
                    "SELECT * FROM project_rules WHERE until_ts > 0 AND until_ts <= ?1 ORDER BY id",
                    params![now],
                )
            })
            .unwrap_or_default();
        for rule in rows {
            let id = rule["id"].as_i64().unwrap_or(0);
            let project = rule["project_id"].as_i64().unwrap_or(0);
            let (given, until) = (
                rule["created_ts"].as_i64().unwrap_or(0),
                rule["until_ts"].as_i64().unwrap_or(0),
            );
            // In the record first: an end the record does not have is not made.
            if self
                .rec(
                    "workroom",
                    "project.rule_lapsed",
                    &format!("project/{project}"),
                    json!({"project": project, "tool": rule["tool"], "prefix": rule["prefix"], "given": given,
                        "until": until, "days": (until - given + 43_200) / 86_400, "now": now, "principal": "clock"}),
                )
                .is_err()
            {
                continue;
            }
            let _ =
                self.db(|c| db::exec(c, "DELETE FROM project_rules WHERE id = ?1", params![id]));
            self.emit(0, 0, "state", json!({"project": project}));
        }
    }
}
