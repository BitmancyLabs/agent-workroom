// One line on the project's page when the project's last finished tasks keep clashing in the same file, with a way out:
// a task that looks at how the file is used, filled in for the person to read and create. It asks for nothing: it is
// not among what waits for the person, and it goes away by itself (`engine/clashing_files.rs`).
import { keepPreviousData, useQuery } from "@tanstack/react-query";
import { FileDiff } from "lucide-react";
import { Button } from "@/components/ui/button";
import { logAction } from "@/components/workbench/log";
import { act, api } from "../lib/api";
import { newTask } from "../lib/newTask";
import { queryClient } from "../lib/query";
import { useLiveReread } from "../lib/soon";

type Clash = { file: string; tasks: number; of: number; title: string; prompt: string };

// `finished`: how many of the project's tasks are finished. It is counted again when that changes, when the project's
// settings do, and each time the page is opened: a file can be taken apart with no word to Workroom.
export function ClashingFile({ projectId, finished }: { projectId: number; finished: number }) {
  const address = `/api/projects/${projectId}/clashes`;
  const q = useQuery<{ clash: Clash | null }>({ queryKey: ["clashes", projectId, finished], staleTime: 0, placeholderData: keepPreviousData, queryFn: () => api("GET", address) });
  useLiveReread([["clashes", projectId]], (e) => e.kind === "state" && e.data?.project === projectId, { ms: 300, mode: "throttle" });
  // Nothing the person asked for: when it can't be read, nothing is said.
  const c = q.data?.clash;
  if (!c) return null;
  const quiet = async () => {
    logAction("project.clash_quiet", { id: projectId });
    if (await act(() => api("POST", `${address}/quiet`, { file: c.file }), `You won't hear about ${c.file} again in this project.`)) await queryClient.invalidateQueries({ queryKey: ["clashes", projectId] });
  };
  return (
    <section id="pp-clash" aria-label="A file finished tasks keep clashing in" className="flex min-w-0 flex-wrap items-center gap-x-4 gap-y-2 rounded-2xl border bg-card px-4 py-3">
      <p className="flex min-w-0 flex-1 basis-72 items-start gap-2 text-pretty text-sm">
        <FileDiff className="mt-0.5 size-4 flex-none text-muted-foreground" aria-hidden />
        <span className="min-w-0 wrap-anywhere"><span className="font-medium">{c.file}</span>{` was changed in two places at once in ${c.tasks === c.of ? "each" : c.tasks} of the last ${c.of} finished tasks. That held finished work up.`}</span>
      </p>
      <span className="flex flex-wrap items-center gap-2">
        <Button id="pp-clash-task" size="sm" variant="outline" className="wb-press rounded-full" title="Opens New task, filled in. Nothing starts until you create it."
          onClick={() => { logAction("project.clash_task", { id: projectId }); newTask(projectId, { title: c.title, prompt: c.prompt }); }}>Make a task for it</Button>
        <Button id="pp-clash-quiet" size="sm" variant="ghost" className="wb-press h-auto min-h-8 whitespace-normal rounded-full text-muted-foreground" onClick={() => void quiet()}>Don't tell me again about this file</Button>
      </span>
    </section>
  );
}
