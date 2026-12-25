// A choice of workspace, the same wherever one is picked: "None" first, then an organization's workspaces.
import type { Option } from "./Choose";
import type { Workspace } from "./org";

/** `word`: what the project says now. Where it names one that cannot be used, that stands in the list, so that the
 *  choice shows what is and another can be picked. `none`: other words for none, where nothing beside the menu says
 *  what it is a choice of. */
export function workspaceOptions(all: Workspace[], word?: string | null, none = "None"): Option[] {
  const lost = word && !all.some((w) => w.id === word) ? word : "";
  return [["", none], ...all.map((w): Option => [w.id, w.name ?? w.id, w.about]), ...(lost ? [[lost, lost, "It is not there, or its file cannot be used"] as Option] : [])];
}
