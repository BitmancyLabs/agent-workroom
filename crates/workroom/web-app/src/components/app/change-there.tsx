// The way from a reason to the place where a person changes what it is about. The server says which place that is, beside
// the reason in words (`change`: engine/for_project.rs, `Stands`); the page reads nothing out of the words.
import { ArrowRight } from "lucide-react";
import { Button } from "@/components/ui/button";
import { openProjectSettings } from "@/lib/openSettings";
import { setOrg, useOrg } from "@/lib/org";
import { hide } from "@/lib/overlay";
import { go as goThere, place, useNav } from "@/lib/route";

/** `workflow`: the project's own (`id`, or empty: the page where it is chosen). `webhook`, `workspace`: by `id`.
 *  `coordinator`, `project` (which workspace it is in): in the settings of the project. */
export type Change = { what: "workflow" | "coordinator" | "webhook" | "workspace" | "project"; id: string };
const WORDS: Record<Change["what"], string> = {
  workflow: "Change its workflow", coordinator: "Open its coordinator", webhook: "Open the webhook", workspace: "Open the workspace", project: "Choose its workspace",
};

/** `project`, `org`: the project the reason is about, and its organization, which is opened first. */
export function ChangeThere({ change, project, org }: { change: Change | null | undefined; project: number | undefined; org: string }) {
  const { go } = useNav();
  const now = useOrg().id;
  if (!change || !WORDS[change.what] || project === undefined) return null;
  const { what, id } = change;
  const open = async () => {
    if (!await setOrg(org)) return;
    if (what === "coordinator" || what === "project") return void openProjectSettings(project, what === "project" ? "workspace" : what);
    hide("project-settings");
    // Of another organization it cannot stand beside a task of this one: it opens in full.
    (org === now ? go : goThere)(what === "workflow" ? place("workflows", [], id ? { use: id, project: String(project) } : {})
      : what === "webhook" ? place("triggers", [], { hook: id }) : place("orgs", [], { org, workspace: id }));
  };
  return (
    <Button type="button" variant="outline" data-change={what} className="wb-press h-9 self-start rounded-full px-4" onClick={() => void open()}>{WORDS[what]}<ArrowRight /></Button>
  );
}
