/* eslint-disable @typescript-eslint/no-explicit-any */
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { Textarea } from "@/components/ui/textarea";
import { api } from "../../lib/api";
import { goesOnline } from "../../lib/words";
import { CardFoot, CardRow, useCardSave } from "./cards";

/** Whether finished work can go in through a pull request, and where (`engine/finish_pull.rs`). */
export type FinishBy = { online: boolean; rules: boolean; can: "github" | "elsewhere" | ""; repo: string; base: string };
export const useFinishBy = (projectId?: number) =>
  useQuery<FinishBy>({ queryKey: ["finish-by", projectId], queryFn: () => api("GET", `/api/projects/${projectId}/finish-by`), enabled: !!projectId,
    // A copy online is given to a project in a terminal, so coming back from there asks again.
    refetchOnMount: "always", refetchOnWindowFocus: "always" });
/** Shown only where the project has a copy online, or was set to send its work there. */
export const finishByShown = (by?: FinishBy) => !!by && (by.can !== "" || by.online);

/** What GitHub says of merging by itself there (`engine/pull_rules.rs`): asked only when that is chosen. */
type FinishRules = { can: boolean; why: string; waits_for: ("checks" | "review" | "queue")[]; url: string };
const WAITS = { checks: "the checks it asks for have passed", review: "somebody has approved it", queue: "its turn has come in GitHub's own line" };

function RulesThere({ projectId, base }: { projectId: number; base: string }) {
  const { data, error, isLoading } = useQuery<FinishRules>({ queryKey: ["finish-rules", projectId], queryFn: () => api("GET", `/api/projects/${projectId}/finish-rules`), retry: false, refetchOnMount: "always", refetchOnWindowFocus: "always" });
  if (isLoading) return <p className="dim small" id="ps-by-rules">Asking GitHub what it waits for…</p>;
  if (error || !data) return <p className="warn-text small" id="ps-by-rules">{(error as any)?.message || "GitHub could not be asked."}</p>;
  if (!data.can) return <p className="warn-text small" id="ps-by-rules">{data.why} <a className="link" href={data.url} target="_blank" rel="noopener noreferrer">Open its settings on GitHub</a></p>;
  if (!data.waits_for.length) return <p className="warn-text small" id="ps-by-rules">{`GitHub shows no rules for ${base}: what you finish is merged there at once, without waiting for a check or for anybody. If it should wait, set rules for ${base} on GitHub first.`}</p>;
  return <p className="dim small" id="ps-by-rules">{`For ${base}, GitHub merges once ${data.waits_for.map((w) => WAITS[w]).join(", and ")}.`}</p>;
}

// How finished work goes in: straight into the project here, or online first, as a pull request that somebody merges, or
// that GitHub merges by itself once the repository's rules are met.
type How = "" | "online" | "rules";
export function ProjectFinishBy({ p, by }: { p: any; by: FinishBy }) {
  const saved: How = !goesOnline(p) ? "" : p.finish_merge === "rules" ? "rules" : "online";
  const [how, setHow] = useState<How>(saved);
  const [hold, setHold] = useState<string>(p.finish_hold ?? "");
  const { why, edited, save } = useCardSave(`/api/projects/${p.id}/finish-by`);
  const cannot = by.can !== "github" && !saved;
  return (
    <section className="settings-sec" data-section="finish-by" id="ps-by"><h3 className="text-balance">How finished work goes in</h3>
      <p className="dim small">{by.can === "github"
        ? `This project has a copy online: ${by.repo}. If others look at work there before it counts, Finish can send yours there.`
        : "This project has a copy online, but not on github.com. Sending finished work there as a pull request works only with GitHub so far."}</p>
      <CardRow name="finish_by" label="When you press Finish" htmlFor="ps-by-online"
        help="Into the project: the work goes into the project folder at once. Online: you see where it goes and send it as a pull request. Once it is merged there, by somebody or by GitHub itself as you choose here, it comes into the project folder and the task is finished. Workroom never merges it. A command after Finish runs once it is merged. A task that changed several projects cannot go in this way yet.">
        <select id="ps-by-online" value={how} disabled={cannot} onChange={(e) => { setHow(e.target.value as How); edited(); }}>
          <option value="">It goes into the project</option>
          <option value="online">It goes online, and somebody merges it there</option>
          <option value="rules">It goes online, and GitHub merges it once its rules are met</option>
        </select>
      </CardRow>
      {how === "rules" && by.can === "github" ? <RulesThere projectId={p.id} base={by.base} /> : null}
      {how === "rules" ? <CardRow name="finish_hold" label="Files a person merges" htmlFor="ps-by-hold"
        help="Work that changes one of these goes online too, but GitHub does not merge it by itself: somebody does that there. One file or folder a line, such as contracts/ or prices.csv, with * for any letters of a name. A name alone counts wherever it lies in the project.">
        <Textarea id="ps-by-hold" className="min-h-20 w-72 max-w-full font-mono text-xs" rows={3} value={hold} spellCheck={false} placeholder={"none"} onChange={(e) => { setHold(e.target.value); edited(); }} />
      </CardRow> : null}
      {/* Whose sign-in GitHub is asked with: the one of gh, or git's for this repository (`engine/pull_key.rs`). */}
      {how ? <p className="dim small" id="ps-by-key">{saved && p.finish_key === "git"
        ? `Pull requests on ${by.repo} are opened and looked after with the sign-in git uses there, as the one of gh may not.`
        : `Pull requests are opened with the sign-in of gh, GitHub's own program, or, where that one may not, with the one git uses for ${by.repo}.`}</p> : null}
      <CardFoot id="ps-by-save" words="Save" same={how === saved && (how !== "rules" || hold.trim() === (p.finish_hold ?? ""))} why={why} onSave={() => void save({ online: how !== "", rules: how === "rules", hold: how === "rules" ? hold : undefined }, {
        said: how === "rules" ? `Saved: Finish sends work to ${by.repo} as a pull request, and GitHub merges it once its rules are met${hold.trim() ? ", except work that changes a file a person merges" : ""}. This counts from your next Finish on.`
          : how ? `Saved: Finish sends work to ${by.repo} as a pull request, and somebody merges it there.`
          : "Saved: Finish puts work into the project. What is online already is followed until it is merged or closed, and more of it goes there too.",
      })} />
    </section>
  );
}
