// The projects' table under Tasks: each project's folder, base branch, check command and its own settings. The check
// is changed in the project's settings, beside the rest of what it sets of its own.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { openProjectDialog } from "./AddProject";
import { FolderGit2 } from "lucide-react";
import { NothingYet } from "@/components/app/nothing-yet";
import { NothingThere } from "@/components/app/workspace-choice";
import { openProjectSettings } from "../lib/openSettings";
import { place, useNav } from "../lib/route";
import { afterTurns, checkWhen, finishButton } from "../lib/words";
import type { Here, LookedAt } from "../lib/here";

// What a list of projects says when the open organization has none, and that one added now is put in it.
export const noProjectYet = (here: Here) => (here.many ? `No project in ${here.name} yet` : "No project yet");
export const addedHere = (here: Here) => (here.many ? ` One you add now is put in ${here.name}.` : "");

// A project's check, in short: the command, or that there is none, and the way to its settings, where it is changed.
function CheckSummary({ p }: { p: any }) {
  const when = checkWhen(p);
  const more = [when === "asked" ? "runs only when asked" : when === "finish" ? `runs at ${finishButton(p)}, ${afterTurns(p.quick_check)}` : "", p.check_prepare ? `prepares with ${p.check_prepare}` : "",
    p.check_carry ? `carries ${p.check_carry}` : ""].filter(Boolean).join("; ");
  return (
    <div className="check-box">
      <div className="row check-row">
        {p.check_command ? <code className="check-shown mono small grow" title={more || undefined}>{p.check_command}</code> : <span className="check-shown dim small grow">none</span>}
        <button className="check-edit link" type="button" onClick={() => void openProjectSettings(p.id, "check")}>{p.check_command ? "Change" : "Set one"}</button>
      </div>
      {more ? <div className="dim small">{more}</div> : null}
    </div>
  );
}

export function ProjectTable({ look }: { look: LookedAt }) {
  const { go } = useNav();
  const { here } = look;
  if (!here) return null;
  if (look.word && !here.projects.length) return <NothingThere icon={FolderGit2} look={look} what="project" />;
  if (!here.projects.length) return <NothingYet icon={FolderGit2} title={noProjectYet(here)} body={`A project is a folder agents work in, on copies of their own.${addedHere(here)}`} label="Add a project" run={openProjectDialog} />;
  return (
    <table className="projects">
      <thead><tr>{["project", "folder", "base", "check command", "its own settings"].map((x) => <th key={x}>{x}</th>)}</tr></thead>
      <tbody>{here.projects.map((p: any) => (
        <tr data-project={p.id} key={p.id}>
          <td className="p-name"><button type="button" className="project-page-open link" title="The project's page" onClick={() => go(place("project", [String(p.id)]))}>{p.name}</button>
            {p.archived_ts > 0 ? <span className="p-held dim small"> archived</span> : p.paused_ts > 0 ? <span className="p-held dim small"> paused</span> : null}</td><td className="mono dim p-path">{p.path}</td>{p.history ? <td className="dim small p-base" data-label="base" title="Workroom keeps this folder's history itself">kept by Workroom</td> : <td className="mono p-base" data-label="base">{p.base_branch}</td>}
          <td className="p-check" data-label="check command"><CheckSummary p={p} /></td>
          <td className="p-own"><button className="project-settings-open" type="button" title="What this project's agents may reach and do, in place of what every project has" onClick={() => void openProjectSettings(p.id)}>
            {p.own_settings?.length ? `${p.own_settings.length} of its own` : "as every project"}</button></td>
        </tr>
      ))}</tbody>
    </table>
  );
}
