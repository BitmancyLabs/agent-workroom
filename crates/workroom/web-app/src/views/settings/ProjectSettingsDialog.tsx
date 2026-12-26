/* eslint-disable @typescript-eslint/no-explicit-any */
import { useEffect, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { ConsentNote } from "@/components/app/consent";
import { WaitingDialog } from "@/components/app/fetched";
import { api } from "../../lib/api";
import { useAppState } from "../../lib/appState";
import { hasWorkspaces, useHere } from "../../lib/here";
import { workspaceForm } from "../../lib/workspaces";
import { byId, hide } from "../../lib/overlay";
import { CHOICE_WORDS, RULE_WORDS } from "../../lib/settingWords";
import { everyoneWords, heldWords, limitOn, ownBesideEveryone, valueWords, type LevelRow } from "../../lib/levels";
import { WhereFrom } from "../Levels";
import { openSettings, projectFns, projectQueued } from "../../lib/openSettings";
import { SharedFolders } from "../../task/Shares";
import { ProjectNewTasks, ProjectPauseArchive } from "../../pages/ProjectControls";
import { go, place } from "../../lib/route";
import { PROJECT_PARTS } from "../../lib/projectParts";
import { finds, rowsFound, wordsOf } from "../../lib/settingsFind";
import { NothingFound, SettingsSearch } from "@/components/app/settings-search";
import { ProjectMadeFiles } from "../MadeFiles";
import { afterSave, closeSettings, Unusable } from "./bothWindows";
import { ProjectAfterCombine, ProjectAfterFinish, ProjectSetup } from "./CommandCards";
import { defaultOf, SettingRow, useSaver, type Scope } from "./controls";
import { ProjectDirections } from "./ProjectDirections";
import { ProjectAllowed } from "./ProjectAllowed";
import { ProjectCheck } from "./ProjectCheck";
import { ProjectCoordinator } from "./ProjectCoordinator";
import { ProjectInstructions } from "./ProjectInstructions";
import { ProjectIntake } from "./ProjectIntake";
import { ProjectOwnWords } from "./ProjectOwnWords";
import { ownWordsOf } from "../../lib/ownWords";
import { ProjectPackages } from "./ProjectPackages";
import { ProjectWorkspace } from "./ProjectWorkspace";
import { ProjectBudgets } from "./ProjectBudgets";
import { ProjectMemoryDays } from "./ProjectMemoryDays";
import { finishByShown, ProjectFinishBy, useFinishBy } from "./ProjectFinishBy";
import { ProjectSameFiles } from "./ProjectSameFiles";
import { ProjectTogether } from "./ProjectTogether";

// ------------------------------------------------------------------ a project's own settings

// Each setting a project can have, with its own value, or the one every project has and a way back to it.
const words = (x: string | null | undefined) => (x === null || x === undefined ? "the default" : x === "" ? "none" : CHOICE_WORDS[x] ?? x);

export function ProjectSettingsDialog() {
  const st = useAppState();
  const [v, setV] = useState<any>(projectQueued);
  // What a read or a save answers, when it comes: left alone when another project's settings are open by then.
  const take = (now: any) => setV((shown: any) => (shown?.project === now.project ? now : shown));
  const [typed, setTyped] = useState("");
  const { marks, save } = useSaver();
  const here = useHere();
  // Python packages is a part only where the project lists some: the search counts it only then.
  const pk = useQuery({ queryKey: ["project-packages", v?.project], queryFn: () => api("GET", `/api/projects/${v.project}/packages`), enabled: !!v });
  // How finished work goes in is a choice only where the project has a copy online.
  const by = useFinishBy(v?.project);
  useEffect(() => {
    const fn = () => { setV(projectQueued); setTyped(""); };
    projectFns.add(fn);
    return () => { projectFns.delete(fn); };
  }, []);
  if (!v) return <WaitingDialog id="project-settings" />;
  const project = st?.projects?.find((p: any) => p.id === v.project);
  const name = project?.name ?? v.path;
  // While words are typed in the search, only the parts and the rows they find show. A part is hidden, not taken away,
  // so what is typed in its boxes and not yet saved is kept.
  const look = wordsOf(typed), finding = look.length > 0;
  const partFound = (id: string, ...more: string[]) => finds(look, ...(PROJECT_PARTS.find(([k]) => k === id)?.slice(1) ?? []), ...more);
  const parts: Record<string, boolean> = {
    workspace: hasWorkspaces(here) && partFound("workspace", ...[...here.workspaces, ...here.unusable].map((w) => w.name ?? w.id)),
    instructions: !!project && partFound("instructions"), "new-tasks": !!project && partFound("new-tasks"), coordinator: !!project && partFound("coordinator"), budgets: !!project && !!here && partFound("budgets"),
    setup: !!project && partFound("setup"), packages: !!project && !!pk.data?.lists?.length && partFound("packages"), check: !!project && partFound("check"),
    together: !!project?.together && partFound("together"), directions: !!project && partFound("directions"), shares: partFound("shares"), "finish-by": !!project && finishByShown(by.data) && partFound("finish-by"), after: !!project && partFound("after"), combine: !!project && partFound("combine"), intake: partFound("intake", "Schedules timers items hooks intake"),
    made: !!project && partFound("made"), "same-files": !!project && partFound("same-files"), "old-notes": !!project && partFound("old-notes"), "own-words": !!project && partFound("own-words"),
    pause: !!project && partFound("pause"), allowed: partFound("allowed", "Always allowed in this project permissions take back"),
  };
  const found = (k: string): any[] => rowsFound(look, v.settings.filter((r: any) => r.section === k), (r: any) => [r.label, r.help, r.key],
    [...(PROJECT_PARTS.find(([id]) => id === k)?.slice(1) ?? []), v.sections.find((x: [string, string]) => x[0] === k)?.[1]]);
  const total = finding ? v.sections.reduce((sum: number, [k]: [string, string]) => sum + found(k).length, 0) + Object.values(parts).filter(Boolean).length : null;
  const groups: [string, string][] = v.sections.filter(([k]: [string, string]) => found(k).length > 0);
  return (
    <div className="panel settings narrow-settings" role="dialog" aria-modal="true" aria-labelledby="ps-title">
      <div className="settings-head"><h2 className="text-balance" id="ps-title">{`Settings of ${name}`}</h2><span className="grow"></span><button id="ps-close" className="primary" type="button" onClick={() => hide("project-settings")}>Done</button></div>
      <SettingsSearch id="ps-find" label="Search this project's settings" value={typed} onChange={setTyped} found={total} />
      <p className="dim small" hidden={finding}>An agent that works on this project runs with what is set here. What this project does not set, it takes from every project's settings. A change is used without a restart: a rule at once, the rest from the agent's next turn.</p>
      <ConsentNote id="ps-consent" needed={!!v.consent_needed} before={closeSettings} />
      <Unusable problem={v.problem} />
      <div id="ps-body" className="settings-body" key={v.project}>
        {total === 0 ? <NothingFound id="ps-none" typed={typed} clear={() => setTyped("")} body="Try another word. What holds for every project is in Settings." /> : null}
        <div hidden={finding}><WhereFrom lv={v.levels} bare open={(level, row) => {
          // Each level opens where its value is changed: Settings for this computer, Organizations, or the row below.
          if (level === "computer") { hide("project-settings"); void openSettings(row?.section ?? "agent"); }
          else if (level === "org" || level === "workspace") { hide("project-settings"); go(level === "org" ? place("orgs") : workspaceForm(v.levels)); }
          else {
            const at = row ? document.querySelector<HTMLElement>(`#ps-body .setting[data-key="${row.key}"]`) : byId("ps-new-tasks");
            at?.scrollIntoView({ block: "center" }); at?.querySelector<HTMLElement>("button, input")?.focus();
          }
        }} /></div>
        {hasWorkspaces(here) ? <div hidden={!parts.workspace}><ProjectWorkspace v={v} here={here} onSaved={(nv) => { take(nv); afterSave(); }} /></div> : null}
        {project ? <div hidden={!parts.instructions}><ProjectInstructions key={project.id} p={project} /></div> : null}
        {project ? <div hidden={!parts["new-tasks"]}><ProjectNewTasks key={`nt${project.id}`} p={project} st={st} here={here} gets={v.new_tasks} onSaved={() => void api("GET", `/api/projects/${v.project}/settings`).then(take, () => {})} /></div> : null}
        {project ? <div hidden={!parts.coordinator}><ProjectCoordinator key={`${project.id}\n${project.lead_on}\n${project.lead_agent}\n${project.lead_may}\n${project.lead_wakes}`} p={project} st={st} /></div> : null}
        {project && here ? <div hidden={!parts.budgets}><ProjectBudgets p={project} here={here} /></div> : null}
        {groups.map(([k, title]) => (
          <section key={k} className="settings-sec" data-section={k}><h3 className="text-balance">{title}</h3>
            {found(k).map((r: any) => {
              const every = r.every_project ?? defaultOf(r);
              const rule = RULE_WORDS[r.key]?.[1];
              const lr: LevelRow | undefined = v.levels?.rows?.find((x: LevelRow) => x.key === r.key);
              const everyone = lr?.for_everyone ? everyoneWords(v.levels, lr) : undefined;
              const shown = everyone ? lr?.in_use : r.value ?? every;
              const scope: Scope = {
                id: `p${v.project}`, own: r.value, inherited: every,
                everyone,
                from: everyone && r.value === null ? `set by ${v.levels.org.name}` : r.value === null ? `inherits every project's: ${words(every)}` : "this project's own",
                source: r.value === null ? (lr?.levels.computer !== null && lr?.levels.computer !== undefined ? "computer" : "builtin") : "project",
                limit: limitOn(v.levels, lr).word, limitBy: limitOn(v.levels, lr).by,
                note: lr?.not_as_set ? lr.not_as_set
                  : everyone ? (r.value !== null ? ownBesideEveryone(lr!, r.value) : lr!.from === "workspace" ? heldWords(v.levels, lr!) : null)
                  : lr?.held ? `${heldWords(v.levels, lr).slice(0, -1)}, so ${valueWords(lr, r.value ?? every)} is not used here.`
                  : lr?.list ? (r.value !== null ? "This list takes the place of this computer's list: it does not add to it." : "Uses this computer's list. A list set here takes its place, not adds to it.") : null,
                resetWords: everyone ? "Take it out" : "Use every project's", unsetWords: `As every project (${words(every)})`,
                means: rule && shown && rule[shown] ? `${CHOICE_WORDS[shown] ?? shown}: ${rule[shown]}.` : "",
                save: (value) => void save(`p${v.project}:${r.key}`, async () => { take(await api("POST", `/api/projects/${v.project}/settings`, value === null ? { key: r.key, unset: true } : { key: r.key, value })); afterSave(); }),
              };
              return <SettingRow key={r.key} r={r} scope={scope} marks={marks} />;
            })}
          </section>
        ))}
        {project ? <div hidden={!parts.setup}><ProjectSetup key={`setup:${project.id}\n${project.task_setup ?? ""}`} p={project} /></div> : null}
        {project ? <div hidden={!parts.packages}><ProjectPackages key={`packages:${project.id}`} p={project} tools={v.settings.find((r: any) => r.key === "agent.tools")} onSettings={(nv) => { take(nv); afterSave(); }} /></div> : null}
        {project ? <div hidden={!parts.check}><ProjectCheck key={`${project.id}\n${project.check_command}\n${project.check_prepare}\n${project.check_carry}\n${project.check_when}\n${project.check_fix}\n${project.check_needs}\n${project.check_ci}\n${project.check_ci_again}\n${project.quick_check}`} p={project} /></div> : null}
        {project ? <div hidden={!parts["own-words"]}><ProjectOwnWords key={`own:${project.id}\n${ownWordsOf(project)?.task ?? ""}`} p={project} st={st} /></div> : null}
        {project ? <div hidden={!parts.made}><ProjectMadeFiles key={`made:${project.id}\n${project.made_files ?? ""}\n${project.made_command ?? ""}`} p={project} found={finding && parts.made} /></div> : null}
        {project ? <div hidden={!parts["same-files"]}><ProjectSameFiles key={`same:${project.id}\n${project.same_files}`} p={project} /></div> : null}
        {project ? <div hidden={!parts["old-notes"]}><ProjectMemoryDays key={`old:${project.id}\n${project.memory_days}`} p={project} /></div> : null}
        {project?.together ? <div hidden={!parts.together}><ProjectTogether key={`together:${project.id}\n${project.together}`} p={project} /></div> : null}
        <section className="settings-sec" data-section="shares" id="ps-shares" hidden={!parts.shares}><h3 className="text-balance">Shared folders</h3>
          <p className="dim small">Folders every task of this project may read, such as another project's code or a folder of notes. Each is shown read-only at /opt/ref/NAME from the agent's next turn; it can never change them. An agent can also ask for a folder, and you allow it on a card. These are your answers, not settings: they do not change "Before you start".</p>
          <SharedFolders id="ps-share-list" projectId={v.project} st={st} />
        </section>
        {project ? <div hidden={!parts.directions}><ProjectDirections key={`directions:${project.id}`} id={project.id} /></div> : null}
        {project && finishByShown(by.data) ? <div hidden={!parts["finish-by"]}><ProjectFinishBy key={`by:${project.id}\n${project.finish_by ?? ""}\n${project.finish_merge ?? ""}\n${project.finish_hold ?? ""}`} p={project} by={by.data!} /></div> : null}
        {project ? <div hidden={!parts.after}><ProjectAfterFinish key={[project.id, project.after_finish, project.after_finish_waits, project.after_group, project.after_group_wait, project.after_group_waits].join("\n")} p={project} /></div> : null}
        {project ? <div hidden={!parts.combine}><ProjectAfterCombine key={[project.id, project.after_combine, project.after_finish, project.after_group, project.finish_by].join("\n")} p={project} /></div> : null}
        <div hidden={!parts.intake}><ProjectIntake key={`${v.project}:${v.intake ?? ""}`} id={v.project} name="This project" word={v.intake ?? ""} onSaved={(nv) => { take(nv); afterSave(); }} /></div>
        {project ? <div hidden={!parts.pause}><ProjectPauseArchive key={`pa${project.id}`} p={project} /></div> : null}
        <div hidden={!parts.allowed}><ProjectAllowed id={v.project} list={v.allowed ?? []} reload={async () => take(await api("GET", `/api/projects/${v.project}/settings`))} /></div>
      </div>
      <dl id="ps-file" className="facts small" hidden={finding}>
        <dt>The project</dt><dd className="mono">{v.path}</dd>
        <dt>Its own settings</dt><dd>{v.file ? <>in the settings file, <span className="mono">{v.file}</span>, under <span className="mono">{`[projects."${v.path}"]`}</span></> : "nowhere yet"}</dd>
        <dt>Its tasks' copies</dt><dd>{v.worktrees ? <>in Workroom's data folder, <span className="mono">{v.worktrees}</span>, one folder per task</> : ""}</dd>
        <dt>In a terminal</dt><dd className="mono">workroom config project DIR set KEY VALUE</dd>
      </dl>
    </div>
  );
}
