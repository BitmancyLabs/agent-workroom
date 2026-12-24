// The accounts a new organization may use, picked while it is made: a login is shared between organizations, so a new one
// gets those a person means it to have, not every one there is. The computer's own logins (a program signed in the
// usual way) are in no organization and stay everyone's; with no account added there is nothing to pick.
import { useEffect, useState } from "react";
import { Button } from "@/components/ui/button";
import type { Account } from "../lib/accounts";
import { useAccounts } from "../lib/queries";

export type Logins = { all: Account[]; picked: string[]; setPicked: (ids: string[]) => void; loading: boolean; failed: boolean; body: { accounts?: string[] } };

/** The accounts of every organization, asked for each time the form for a new one opens, and those picked in it. Until
 *  the answer to that is there, what was read before is not gone by: an account may have been added since. The only
 *  account there is comes picked, unless it is for some organizations only: that is the person's to change. */
export function useLogins(open: boolean): Logins {
  const q = useAccounts({ enabled: open }, true);
  const [opened, setOpened] = useState(0);
  if (open !== opened > 0) setOpened(open ? Date.now() : 0);
  const { refetch } = q;
  useEffect(() => { if (open) void refetch(); }, [open, refetch]);
  const read = opened > 0 && q.dataUpdatedAt >= opened;
  const failed = opened > 0 && !read && q.isError && q.errorUpdatedAt >= opened;
  const all = read ? (q.data?.accounts ?? []).filter((a) => !a.default) : [];
  const [picked, setPicked] = useState<string[]>([]);
  const only = all.length === 1 && !all[0].orgs?.length ? all[0].id : "";
  useEffect(() => setPicked(only ? [only] : []), [open, only]);
  return { all, picked, setPicked, loading: open && !read && !failed, failed, body: all.length ? { accounts: picked } : {} };
}

export function LoginsField({ logins: { all, picked, setPicked, failed } }: { logins: Logins }) {
  if (failed) return <p id="org-logins" className="text-xs text-muted-foreground">Your accounts could not be read, so it starts with all of them. Accounts says which organizations may use each.</p>;
  if (!all.length) return null;
  const flip = (id: string) => setPicked(picked.includes(id) ? picked.filter((x) => x !== id) : [...picked, id]);
  return (
    <div id="org-logins" role="group" aria-label="Accounts it may use" className="grid gap-1.5">
      <span className="text-sm font-medium">Accounts it may use</span>
      <div className="flex flex-wrap gap-1.5">
        {all.map((a) => <Button key={a.id} type="button" size="sm" variant={picked.includes(a.id) ? "default" : "outline"} data-account={a.id}
          aria-pressed={picked.includes(a.id)} onClick={() => flip(a.id)}>{a.label || a.id}</Button>)}
      </div>
      <span className="text-xs text-muted-foreground">
        {picked.length ? "Its agents can run as these" : "None picked: its agents can run"}{picked.length ? ", and" : " only"} as this computer&rsquo;s own logins. You can change it on Accounts.
      </span>
    </div>
  );
}
