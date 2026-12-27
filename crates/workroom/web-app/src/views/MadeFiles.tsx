/* eslint-disable @typescript-eslint/no-explicit-any */
import { useState } from "react";
import { ChevronDown } from "lucide-react";
import { Textarea } from "@/components/ui/textarea";
import { CardFoot, CardRow, CommandRow, useCardSave, useField } from "./settings/cards";

// The files of a project that a command writes (a built page, a lock file), and that command: where a task and the
// project both changed one, Workroom runs it on the two combined, and no agent is asked (`engine/made.rs`).
// Most projects have none, so while nothing is set it is folded to its heading and a line; `found`: the settings'
// search shows it, open. Typing in it keeps it open when the search ends.
export function ProjectMadeFiles({ p, found }: { p: any; found: boolean }) {
  const saved = { files: p.made_files ?? "", command: p.made_command ?? "" };
  const [open, setOpen] = useState(!!(saved.files || saved.command));
  const card = useCardSave(`/api/projects/${p.id}/made-files`);
  const [files, setFiles] = useField<string>(card, saved.files);
  const [command, setCommand] = useField<string>(card, saved.command);
  const { why, save } = card;
  const tidy = (t: string) => t.split("\n").map((l) => l.trim()).filter(Boolean).join("\n");
  const same = tidy(files) === saved.files && command.trim() === saved.command;
  // The answer names the files that are not there, which may be a slip: a warning, though it is saved.
  const onSave = () => void save({ files, command }, { said: (r) => {
    const missing: string[] = r.not_there ?? [];
    return missing.length ? { warning: `Saved. The project has no ${missing.join(", ")} now: look at how it is written, unless the command is still to make it.` }
      : command.trim() ? "Saved: Workroom writes these files again itself from now on." : "Saved: no such files.";
  } });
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
        <p id="ps-made-not-kept" className="dim small">Once a task is finished, Workroom does not keep its copy of the project for these files alone, because the command can write them again. So name a folder only when everything in it is written by the command.</p>
      </details>
      <CardRow name="made_files" label="Files" htmlFor="ps-made-files" help="One on each line, from the project's top folder. A folder means every file in it.">
        <Textarea id="ps-made-files" className="mono w-80 max-w-full" rows={3} value={files} placeholder={"e.g. package-lock.json\nweb/built"} autoComplete="off" spellCheck={false}
          onChange={(e) => { setFiles(e.target.value); setOpen(true); }} />
      </CardRow>
      <CommandRow name="made_command" id="ps-made-command" label="Command that writes them" help="What you would type in a terminal in the project's folder. Only you can set it, never an agent. Leave both empty for none."
        value={command} placeholder="e.g. npm run build (none)" same={same} onChange={(v) => { setCommand(v); setOpen(true); }} onSave={onSave} />
      <CardFoot id="ps-made-save" words="Save these files" same={same} why={why} onSave={onSave} />
    </details></section>
  );
}
