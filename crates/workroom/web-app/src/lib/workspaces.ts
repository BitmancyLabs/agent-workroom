// A choice of workspace, the same wherever one is picked: "None" first, then an organization's workspaces.
import type { Option } from "./Choose";
import type { Levels } from "./levels";
import type { Workspace } from "./org";
import { place } from "./route";

/** `word`: what the project says now. Where it names one that is not there, that stands in the list, so that the choice
 *  shows what is and another can be picked. `none`: other words for none, where nothing beside the menu says what it is a
 *  choice of. `unusable`: those that cannot be used, said to be so and why; the server refuses to put a project in one. */
export function workspaceOptions(all: Workspace[], word?: string | null, none = "None", unusable: Workspace[] = []): Option[] {
  const lost = word && ![...all, ...unusable].some((w) => w.id === word) ? word : "";
  return [["", none], ...all.map((w): Option => [w.id, w.name ?? w.id, w.about]), ...unusable.map((w): Option => [w.id, `${w.id} (cannot be used)`, w.problem]),
    ...(lost ? [[lost, lost, "It is not there, or its file cannot be used"] as Option] : [])];
}

/** Where the workspace that a project is in is changed: its form, on the Organizations page. */
export const workspaceForm = (lv: Levels) => place("orgs", [], { org: lv.org.id, workspace: lv.workspace?.id });
