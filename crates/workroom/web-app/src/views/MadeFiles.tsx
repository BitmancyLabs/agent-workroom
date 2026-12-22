/* eslint-disable @typescript-eslint/no-explicit-any */
import { useState } from "react";
import { ChevronDown } from "lucide-react";
import { Textarea } from "@/components/ui/textarea";
import { api } from "../lib/api";
import { loadState } from "../lib/appState";
import { toast } from "../lib/toast";

// The files of a project that a command writes (a built page, a lock file), and that command: where a task and the
// project both changed one, Workroom runs it on the two combined, and no agent is asked (`engine/made.rs`).
// Most projects have none, so while nothing is set it is folded to its heading and a line; `found`: the settings'
// search shows it, open. Typing in it keeps it open when the search ends.
export function ProjectMadeFiles({ p, found }: { p: any; found: boolean }) {
  const saved = { files: p.made_files ?? "", command: p.made_command ?? "" };
  const [open, setOpen] = useState(!!(saved.files || saved.command));
  const [files, setFiles] = useState<string>(saved.files);
  const [command, setCommand] = useState<string>(saved.command);
  const [why, setWhy] = useState("");
  const tidy = (t: string) => t.split("\n").map((l) => l.trim()).filter(Boolean).join("\n");
  const same = tidy(files) === saved.files && command.trim() === saved.command;
  const save = async () => {
    setWhy("");
    try {
      const r = await api("POST", `/api/projects/${p.id}/made-files`, { files, command });
      const missing: string[] = r.not_there ?? [];
      toast(missing.length ? `Saved. The project has no ${missing.join(", ")} now: look at how it is written, unless the command is still to make it.`
        : command.trim() ? "Saved: Workroom writes these files again itself from now on." : "Saved: no such files.", missing.length > 0);
      await loadState().catch(() => {});
    } catch (e) { setWhy((e as Error).message); }
  };
  return (
    <section className="settings-sec" data-section="made-files" id="ps-made"><details id="ps-made-fold" className="group/fold" open={open || found}>
      <summary className="flex cursor-pointer list-none items-center gap-2 [&::-webkit-details-marker]:hidden" onClick={(e) => { e.preventDefault(); if (!found) setOpen(!open); }}>
        <div className="min-w-0 flex-1"><h3 className="text-balance">Files a command writes</h3>
          <p id="ps-made-who" className="dim small group-open/fold:hidden">For projects where a program writes some of the files. Most projects don't need this.</p></div>
        <ChevronDown className="size-4 shrink-0 text-muted-foreground transition-transform duration-200 group-open/fold:rotate-180" aria-hidden />
      </summary>
      <p id="ps-made-what" className="dim small">Name the files that a program writes, not a person, and the command that writes them. When two tasks both changed one, Workroom runs the command and takes a fresh file from it, without asking the agent.</p>
      <details id="ps-made-more" className="small"><summary className="cursor-pointer">More about this</summary>
        <p className="dim small">Such files are a built page, a lock file, or a picture made from a drawing. Mixing two versions of one gives a file that is right for neither, so when you finish or update a task, Workroom combines everything else and has the command write these again.</p>
        <p className="dim small">The command runs on a copy, in a sandbox with no network and no sign-in, after the project's setup if it has one. If it changes other files, they are left out and the conversation says so. If it does not work, nothing is half done: the agent combines the files as before, and you are told why.</p>
      </details>
      <div className="setting" data-key="made_files">
        <div className="setting-text"><label className="setting-label" htmlFor="ps-made-files">Files</label><div className="setting-help">One on each line, from the project's top folder. A folder means every file in it.</div></div>
        <div className="setting-control"><Textarea id="ps-made-files" className="mono w-80 max-w-full" rows={3} value={files} placeholder={"e.g. package-lock.json\nweb/built"} autoComplete="off" spellCheck={false}
          onChange={(e) => { setFiles(e.target.value); setWhy(""); setOpen(true); }} /></div>
      </div>
      <div className="setting" data-key="made_command">
        <div className="setting-text"><label className="setting-label" htmlFor="ps-made-command">Command that writes them</label><div className="setting-help">What you would type in a terminal in the project's folder. Only you can set it, never an agent. Leave both empty for none.</div></div>
        <div className="setting-control"><input id="ps-made-command" type="text" className="mono" value={command} placeholder="e.g. npm run build (none)" autoComplete="off" spellCheck={false}
          onChange={(e) => { setCommand(e.target.value); setWhy(""); setOpen(true); }} onKeyDown={(e) => { if (e.key === "Enter" && !same) void save(); }} /></div>
      </div>
      <div className="row"><span className="grow" /><button id="ps-made-save" type="button" disabled={same} onClick={() => void save()}>Save these files</button></div>
      {why && <p className="del small" role="alert">{why}</p>}
    </details></section>
  );
}
