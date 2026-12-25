// Handing a task's branch on instead of finishing it here: Push branch and Open draft PR, in the bar of Review & finish.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { useQuery } from "@tanstack/react-query";
import { act, api } from "../lib/api";
import { useConfirm } from "@/components/workbench/confirm";

/** Which earlier changes of the project go online with the task's: those that are not there yet. "" for none. */
function alongWords(p: any): string {
  if (!p.along) return `What is on ${p.remote} was never looked at from here: earlier changes of ${p.base} that are not there yet go along.`;
  const { count, named } = p.along;
  if (!count) return "";
  const more = count > named.length ? `; and ${count - named.length} more` : "";
  return `${count === 1 ? "1 earlier change" : `${count} earlier changes`} of ${p.base} ${count === 1 ? "is" : "are"} not online yet and ${count === 1 ? "goes" : "go"} along: ${named.join("; ")}${more}.`;
}

/** Push branch and Open draft PR: for a project whose remote takes work by pull request, where Finish (a merge on this
 *  machine) is not how it lands. The commands run on this machine with the person's own git and gh sign-in, so the
 *  confirm shows them word for word first, and the server runs only what was shown (`engine/publish.rs`). Not
 *  offered for a project with no remote. */
export function HandOn({ id, task }: { id: number; task: any }) {
  const on = !["new", "working", "done", "discarded"].includes(task.state) && !!task.branch;
  const q = useQuery({ queryKey: ["publish", id, task.head_sha ?? "", task.title], queryFn: () => api("GET", `/api/tasks/${id}/publish`).catch(() => null), enabled: on });
  const [dialog, confirm] = useConfirm();
  if (!on || !(q.data as any)?.offered) return null;
  const p: any = q.data;
  const run = async (action: "push" | "draft_pr") => {
    // Asked again: a push before this one, or a look at the remote, changed what goes along.
    const p: any = (await q.refetch()).data;
    const lines: string[] | null = p?.offered ? p[action] : null;
    if (!lines) return;
    const yes = await confirm({
      name: `task-${action.replace("_", "-")}`, yes: action === "push" ? "Push" : "Push and open", no: "Not now",
      title: action === "push" ? `Push ${p.branch} to ${p.remote}?` : `Open a draft pull request of ${p.branch} into ${p.base}?`,
      body: <span className="grid gap-2">
        <span>{`These run on this machine, in ${p.dir}, as you would type them, with your own git${action === "push" ? "" : " and gh"} sign-in and your git hooks. Nothing is merged here. ${p.remote} is ${p.url}.`}</span>
        <span id="publish-what">{`The change goes out as one commit${p.as_person ? ` in your name, ${p.as_person}, with the agent named in its message` : ""}. What the agent wrote and took out again on the way stays here, and so does your branch as it is.`}</span>
        {alongWords(p) ? <span id="publish-along">{alongWords(p)}</span> : null}
        <span id="publish-commands" className="grid gap-1">{lines.map((l) => <code key={l} className="block whitespace-pre-wrap break-all rounded-md bg-muted px-2 py-1 font-mono text-xs text-foreground">{l}</code>)}</span>
        <span>The record keeps what ran and how it ended; the conversation says it too.</span>
      </span>,
    });
    if (!yes) return;
    await act(() => api("POST", `/api/tasks/${id}/publish`, { action, shown: lines }), action === "push" ? "The push runs: the conversation says how it ends." : "The push and the pull request run: the conversation says how they end.");
  };
  return (
    <div id="fin-publish" className="row small w-full">
      {dialog}
      <span className="dim grow">{`Does ${p.remote} take work by pull request? Hand it on there instead of finishing here.`}</span>
      <button id="fin-push" type="button" title={`Runs ${p.push.join("; ")} in the project folder, after you read it`} onClick={() => void run("push")}>Push branch…</button>
      {p.draft_pr ? <button id="fin-draft-pr" type="button" title="Pushes the branch, then opens a draft pull request with gh, after you read the commands" onClick={() => void run("draft_pr")}>Open draft PR…</button>
        : <span className="dim" title={p.no_gh}>Draft PR needs gh</span>}
    </div>
  );
}
