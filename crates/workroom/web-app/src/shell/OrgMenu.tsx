// The menu that switches organization, wherever it opens: from the side column's switcher, and from the line a page
// shows when other organizations have something too (pages/OtherOrgs.tsx). It and the Organizations page are the only
// places that name an organization that is not the open one.
import { Building2, Check, Settings2 } from "lucide-react";
import { DropdownMenuContent, DropdownMenuGroup, DropdownMenuItem, DropdownMenuLabel, DropdownMenuSeparator } from "@/components/ui/dropdown-menu";
import { useSidebar } from "@/components/ui/sidebar";
import { logAction } from "@/components/workbench/log";
import { orgName, switchOrg, useHere } from "../lib/here";
import { useOrg } from "../lib/org";
import { go } from "../lib/route";

// How many wait on the person in another organization.
export const WAITS = "flex-none rounded-full bg-wb-s-amber-bg px-1.5 font-mono text-[11px] text-wb-s-amber wb-num";

export function OrgMenu({ manage }: { manage?: string }) {
  const { org, orgs } = useOrg();
  const here = useHere();
  const { setOpenMobile } = useSidebar();
  const waitingIn = (id: string) => here?.others.find((o) => o.org.id === id)?.waiting ?? 0;
  return (
    <DropdownMenuContent className="w-60">
      <DropdownMenuGroup>
        <DropdownMenuLabel>Organizations</DropdownMenuLabel>
        {orgs.map((o) => (
          <DropdownMenuItem key={o.id} data-org={o.id} onClick={() => { logAction("org.switch", { id: o.id }); switchOrg(o.id); }}>
            <Building2 className="size-4" /><span className="flex-1 truncate">{orgName(o)}</span>{waitingIn(o.id) ? <span className={WAITS} data-waiting={waitingIn(o.id)} title="Waiting on you">{waitingIn(o.id)}</span> : null}{o.id === org?.id ? <Check className="size-4 text-primary" /> : null}
          </DropdownMenuItem>
        ))}
      </DropdownMenuGroup>
      <DropdownMenuSeparator />
      <DropdownMenuItem id={manage} onClick={() => { logAction("nav.open", { id: "orgs" }); setOpenMobile(false); go("orgs"); }}>
        <Settings2 className="size-4" />Manage organizations
      </DropdownMenuItem>
    </DropdownMenuContent>
  );
}
