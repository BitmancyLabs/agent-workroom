// Review & finish: the change as the person reads it before finishing. The files on the left, one file's diff (or all
// of them) in the middle, the check and the record on the right, and a bar whose Finish takes the commit
// read here: a finish of any other commit is refused.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { useEffect, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { api } from "../lib/api";
import { local } from "../lib/words";
import { actionWords, useRecordActions } from "../lib/recordWords";
import { Markdown } from "../lib/Markdown";
import { useVerified } from "../lib/record";
import { Diff, filesWord, type DiffFile, type Size } from "./Diff";
import { FilePreview, previewOf } from "./Preview";
import { saveWhole } from "./ChatFiles";
import { FinishBar, stillThere, type Offered } from "./FinishBar";
import { HowTested } from "./Tested";

export function ReviewPane({ id, v, diff, diffError, files, setLooked, show, words, actions, looked, cut = false }: Offered & {
  id: number; v: any; diff: any; diffError: Error | null; files: DiffFile[]; setLooked: (head: string | null) => void; looked: string | null;
  // The last turn was cut by a restart or a Stop: its work is half done, and Finish is not the first thing offered.
  cut?: boolean;
}) {
  // The one file read, by its path; null for all of them.
  const [picked, setFile] = useState<string | null>(null);
  // The one file of a quick chat is open from the start: it has files to read, and nothing to compare or finish.
  const file = picked ?? (v.chat && files.length === 1 ? files[0].path : null);
  // What the person reads is what Finish takes.
  useEffect(() => { if (diff) setLooked(diff.head || null); }, [diff, setLooked]);
  useEffect(() => { if (picked && !files.some((f) => f.path === picked)) setFile(null); }, [files, picked]);
  const size: Size = {
    files: diff?.files?.length ?? 0,
    add: files.reduce((n, f) => n + f.add, 0),
    del: files.reduce((n, f) => n + f.del, 0),
  };
  return (
    <section id="pane-changes" className="review-screen">
      <div className="rv-top">
        <Summary v={v} ready={!!diff} />
        <Edited files={files} size={size} ready={!!diff} />
      </div>
      <FinishBar id={id} v={v} diff={diff} diffError={diffError} size={size} looked={looked} cut={cut} offered={{ show, words, actions }} />
      <div className="rv-grid">
        <FileList files={files} count={size.files} file={file} setFile={setFile} />
        <ShownChange id={id} diff={diff} files={files} file={file} chat={!!v.chat} />
        <div className="box rv-review">
          {/* A quick chat has files to read, and no check of them. */}
          {v.chat ? null : <HowTested v={v} head={diff?.head} />}
          <RecordOfTask id={id} />
        </div>
      </div>
    </section>
  );
}

/** How long the agent worked and what it said last; nothing until the change is `ready` to read. */
function Summary({ v, ready }: { v: any; ready: boolean }) {
  // A session an earlier version ran a review in is not the task's agent.
  const author = v.sessions.filter((s: any) => s.role !== "reviewer").map((s: any) => s.id);
  const said = [...v.events].reverse().find((e: any) => e.kind === "say" && author.includes(e.session_id))?.data?.text;
  const spent = (v.turns ?? []).reduce((n: number, t: any) => n + Math.max(0, (t.ended_ts || t.started_ts) - t.started_ts), 0);
  const worked = spent < 60 ? `${Math.round(spent)}s` : `${Math.round(spent / 60)}m`;
  return (
    <div className="box rv-summary">
      <div id="rv-by" className="dim small">{ready ? `Worked for ${worked} · written by the agent` : ""}</div>
      <h4>What the agent said last</h4>
      <div id="rv-said" className="say md-say">{!ready ? "" : said ? <Markdown text={said} /> : "(the agent said nothing)"}</div>
    </div>
  );
}

/** The size of the change, and the names of its first two files. */
function Edited({ files, size, ready }: { files: DiffFile[]; size: Size; ready: boolean }) {
  const line = (f: DiffFile) => (f.binary ? f.path : `${f.path} +${f.add}${f.del ? ` −${f.del}` : ""}`);
  return (
    <div className="box rv-edited">
      <div><b id="rv-count">{ready ? `Edited ${filesWord(size.files)}` : ""}</b> <span id="rv-lines" className="mono small">{ready ? <Lines add={size.add} del={size.del} spaced /> : null}</span></div>
      <div id="rv-short" className="mono small">{files.slice(0, 2).map((f) => <div key={f.path}>{line(f)}</div>)}{files.length > 2 ? <div className="dim">{`+${files.length - 2} more`}</div> : null}</div>
    </div>
  );
}

function Lines({ add, del, spaced = false }: { add: number; del: number; spaced?: boolean }) {
  return <><span className="add">{`+${add}`}</span>{spaced ? " " : null}<span className="del">{`−${del}`}</span></>;
}

function FileList({ files, count, file, setFile }: { files: DiffFile[]; count: number; file: string | null; setFile: (path: string | null) => void }) {
  return (
    <div className="box rv-files">
      <h4 className="sec">Changes · <span id="rv-n">{String(count)}</span></h4>
      <div id="rv-files">
        <button className={`rf ${file ? "" : "on"}`} type="button" onClick={() => setFile(null)}><span className="p">All files</span></button>
        {files.map((f) => (
          <button key={f.path} className={`rf ${file === f.path ? "on" : ""}`} type="button" title={f.path} data-file={f.path} onClick={() => setFile(f.path)}>
            <span className="p">{f.path}</span>{f.binary ? null : <Lines add={f.add} del={f.del} />}
          </button>
        ))}
      </div>
    </div>
  );
}

/** The change itself. A file that has a preview (Markdown, a table, a picture) shows it first; its diff is one press
 *  away. Every file of a quick chat (`chat`) does. One that is there still can be saved. */
function ShownChange({ id, diff, files, file, chat }: { id: number; diff: any; files: DiffFile[]; file: string | null; chat: boolean }) {
  const [raw, setRaw] = useState(false);
  const previewed = file && (chat || previewOf(file)) && diff?.head ? file : null;
  const saved = file && diff?.head && stillThere(diff).includes(file) ? file : null;
  return (
    <div className="box rv-diff">
      <div className="rv-diff-head"><span id="rv-file" className="mono">{diff?.patch ? file ?? filesWord(files.length) : ""}</span>
        {previewed ? <PreviewOrDiff raw={raw} setRaw={setRaw} /> : null}
        {saved ? <button id="rv-save" type="button" title="Save this file on the device you are at" onClick={() => void saveWhole({ task: id }, saved, diff.head)}>Save</button> : null}
        <span id="rv-cut" className="dim small">{diff?.cut ? "the patch is cut for length" : ""}</span></div>
      {previewed && !raw ? <FilePreview of={{ task: id }} path={previewed} head={diff.head} />
        : diff ? <Diff files={files} file={file} patch={diff.patch} />
        : <div id="diff" className="diff numbered" />}
    </div>
  );
}

function PreviewOrDiff({ raw, setRaw }: { raw: boolean; setRaw: (raw: boolean) => void }) {
  return (
    <span className="seg rv-view" role="group" aria-label="How the file is shown">
      <button type="button" data-view="preview" className={raw ? undefined : "on"} aria-pressed={!raw} onClick={() => setRaw(false)}>Preview</button>
      <button type="button" data-view="diff" className={raw ? "on" : undefined} aria-pressed={raw} title="The lines added and taken out (the diff)" onClick={() => setRaw(true)}>Changes</button>
    </span>
  );
}

/** The task's newest steps in the record, and whether the record as a whole checks out. */
function RecordOfTask({ id }: { id: number }) {
  useRecordActions();
  const newest = useQuery<any>({ queryKey: ["task", id, "record6"], queryFn: () => api("GET", `/api/record?task=${id}&limit=6`).catch(() => null) });
  const verified = useVerified().data;
  const checksOut = verified ? (verified.ok ? "chain checks out" : "the record does NOT check out") : "";
  return (
    <>
      <h4 className="rv-h spaced" id="rv-record-title">Record for this task</h4>
      <div id="rv-record" className="mono small">
        {(newest.data?.entries ?? []).map((e: any) => <div key={e.seq} data-action={e.action}>{`#${e.seq} ${local(actionWords(e))}`}</div>)}
        <div className={`spaced ${verified?.ok ? "add" : "del"}`}>{checksOut}</div>
      </div>
    </>
  );
}
