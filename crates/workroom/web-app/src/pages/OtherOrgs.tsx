// "Showing Default. 3 more in other organizations": the line a page of one organization's things shows when other
// organizations have some too, so a person who finds this one empty sees that there is more, and a way to go there. It
// gives the number of all of them together and names none; the menu it opens is the side column's (shell/OrgMenu.tsx).
// The pages about this whole computer say the same of their lists (components/app/scope.tsx).
import { useQueries } from "@tanstack/react-query";
import { ChevronsUpDown } from "lucide-react";
import { Button } from "@/components/ui/button";
import { DropdownMenu, DropdownMenuTrigger } from "@/components/ui/dropdown-menu";
import { api } from "@/lib/api";
import { orgName, type Here } from "@/lib/here";
import type { Org } from "@/lib/org";
import { OrgMenu } from "../shell/OrgMenu";

// `more`: what there is more of, in words for the number after them.
export function OtherOrgs({ id, org, orgs, count, more = () => "more" }: {
  id: string; org: string; orgs: Org[]; count: (o: Org) => number | undefined; more?: (n: number) => string;
}) {
  const here = orgs.find((o) => o.id === org);
  const n = orgs.reduce((sum, o) => sum + (o.id === org ? 0 : count(o) ?? 0), 0);
  if (!n) return null;
  return (
    <p id={id} className="flex flex-wrap items-center gap-x-2 text-sm text-muted-foreground" data-scope="org">
      <span>Showing {here ? orgName(here) : org}. <span className="wb-num">{n}</span> {more(n)} in other organizations.</span>
      <DropdownMenu>
        <DropdownMenuTrigger render={<Button variant="link" className="h-10 px-1" data-switch />}>Switch organization<ChevronsUpDown className="size-3.5" /></DropdownMenuTrigger>
        <OrgMenu />
      </DropdownMenu>
    </p>
  );
}

// The same line over a list of tasks: how many open ones the other organizations have.
export function OtherTasks({ id, here }: { id: string; here: Here | null }) {
  if (!here) return null;
  return (
    <div className="kit">
      <OtherOrgs id={id} org={here.id} orgs={here.orgs} count={(o) => here.others.find((x) => x.org.id === o.id)?.open} more={(n) => (n === 1 ? "open task" : "open tasks")} />
    </div>
  );
}

// How many workflows of their own the other organizations have (the built-in ones every organization has are not
// counted), by organization; undefined while one is being read.
export function useOtherWorkflows(org: string, orgs: Org[]): (o: Org) => number | undefined {
  const others = orgs.filter((o) => o.id !== org);
  const lists = useQueries({
    queries: others.map((o) => ({
      queryKey: ["workflows", o.id],
      queryFn: () => api<{ workflows: { builtin: boolean }[] }>("GET", `/api/orgs/${encodeURIComponent(o.id)}/workflows`),
      staleTime: 30_000,
    })),
  });
  return (o) => {
    const i = others.findIndex((x) => x.id === o.id);
    return i < 0 ? undefined : lists[i]?.data?.workflows.filter((w) => !w.builtin).length;
  };
}
