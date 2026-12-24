// Opening Settings, or a project's own settings, from any part of the page: what the dialog shows is read first, handed
// to it here, and the dialog is shown. The dialogs themselves are in views/settings/.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { api } from "./api";
import { laterPages } from "./later";
import { newest } from "./newest";
import { byId, show } from "./overlay";
import { toast } from "./toast";

// Of two opened in a row, the one asked for last shows, whichever is answered last.
const settingsReads = newest(), projectReads = newest();

export let settingsN = 0;
export let queueSettings: any = null;
export let queueSection = "rules";
export const settingsFns = new Set<() => void>();
// `key`: one setting's row in that section, brought into view with the focus in it; else the focus is on Done.
export async function openSettings(section?: string, key?: string) {
  try {
    // The dialog itself, when it is not here yet; one that did not come says so in its place.
    await laterPages.fetch();
    if (!await settingsReads.read(() => api("GET", "/api/settings"), (v) => { queueSettings = v; })) return;
    if (section) queueSection = section;
    settingsN++;
    for (const fn of settingsFns) fn();
    show("settings");
    // The dialog draws on the next render, and a row is there but hidden until its section shows: wait a few frames.
    let tries = 0;
    const place = () => {
      const row = key ? document.querySelector<HTMLElement>(`#settings-body .setting[data-key="${key}"]`) : null;
      if (key && !row?.offsetParent && tries++ < 30) { requestAnimationFrame(place); return; }
      if (!row) { byId("settings-close")?.focus(); return; }
      row.scrollIntoView({ block: "center" });
      row.querySelector<HTMLElement>(".setting-control button, .setting-control input")?.focus({ preventScroll: true });
    };
    setTimeout(place);
  } catch (e) { toast((e as Error).message, true); }
}

export let projectQueued: any = null;
export const projectFns = new Set<() => void>();
// `section`: the part to bring into view and focus (its first box), else the dialog's Done.
// `section` may also be one of the settings' own groups (rules, network, agent: their `data-section`), and `key` one
// setting's row, brought into view instead.
export async function openProjectSettings(id: number, section?: "check" | "instructions" | "coordinator" | "shares" | "new-tasks" | "pause" | "after" | "setup" | "packages" | "levels" | string, key?: string) {
  try {
    await laterPages.fetch();
    if (!await projectReads.read(() => api("GET", `/api/projects/${id}/settings`), (v) => { projectQueued = v; })) return;
    for (const fn of projectFns) fn();
    show("project-settings");
    // The dialog draws on the next render, which the first opening may not have had yet: wait a few frames for it.
    let tries = 0;
    const place = () => {
      const part = key ? document.querySelector<HTMLElement>(`#ps-body .setting[data-key="${key}"]`)
        : section ? byId(`ps-${section}`) ?? document.querySelector<HTMLElement>(`#ps-body [data-section="${section}"]`) : byId("ps-close");
      if (!part && tries++ < 30) { requestAnimationFrame(place); return; }
      if ((section || key) && part) { part.scrollIntoView({ block: "start" }); part.querySelector<HTMLElement>("textarea, input")?.focus(); }
      else part?.focus();
    };
    setTimeout(place);
  } catch (e) { toast((e as Error).message, true); }
}
