/* eslint-disable @typescript-eslint/no-explicit-any */
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { api } from "../../lib/api";
import { goesOnline } from "../../lib/words";
import { CardFoot, CardRow, useCardSave } from "./cards";

/** Whether finished work can go in through a pull request, and where (`engine/finish_pull.rs`). */
export type FinishBy = { online: boolean; can: "github" | "elsewhere" | ""; repo: string; base: string };
export const useFinishBy = (projectId?: number) =>
  useQuery<FinishBy>({ queryKey: ["finish-by", projectId], queryFn: () => api("GET", `/api/projects/${projectId}/finish-by`), enabled: !!projectId,
    // A copy online is given to a project in a terminal, so coming back from there asks again.
    refetchOnMount: "always", refetchOnWindowFocus: "always" });
/** Shown only where the project has a copy online, or was set to send its work there. */
export const finishByShown = (by?: FinishBy) => !!by && (by.can !== "" || by.online);

// How finished work goes in: straight into the project here, or online first, as a pull request that somebody merges.
export function ProjectFinishBy({ p, by }: { p: any; by: FinishBy }) {
  const saved = goesOnline(p);
  const [online, setOnline] = useState(saved);
  const { why, edited, save } = useCardSave(`/api/projects/${p.id}/finish-by`);
  const cannot = by.can !== "github" && !saved;
  return (
    <section className="settings-sec" data-section="finish-by" id="ps-by"><h3 className="text-balance">How finished work goes in</h3>
      <p className="dim small">{by.can === "github"
        ? `This project has a copy online: ${by.repo}. If others look at work there before it counts, Finish can send yours there.`
        : "This project has a copy online, but not on github.com. Sending finished work there as a pull request works only with GitHub so far."}</p>
      <CardRow name="finish_by" label="When you press Finish" htmlFor="ps-by-online"
        help="Into the project: the work goes into the project folder at once. Online as a pull request: you see where it goes and send it, somebody merges it there, and only then does it come into the project folder and the task is finished. Workroom never merges it. A command after Finish runs once it is merged. A task that changed several projects cannot go in this way yet.">
        <select id="ps-by-online" value={online ? "online" : ""} disabled={cannot} onChange={(e) => { setOnline(e.target.value === "online"); edited(); }}>
          <option value="">It goes into the project</option>
          <option value="online">It goes online as a pull request</option>
        </select>
      </CardRow>
      <CardFoot id="ps-by-save" words="Save" same={online === saved} why={why} onSave={() => void save({ online }, {
        said: online ? `Saved: Finish sends work to ${by.repo} as a pull request.` : "Saved: Finish puts work into the project. What is online already is followed until it is merged or closed, and more of it goes there too.",
      })} />
    </section>
  );
}
