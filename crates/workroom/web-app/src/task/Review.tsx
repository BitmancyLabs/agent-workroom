// Review & finish: the change as the person reads it before finishing. The files on the left, one file's diff (or all
// of them) in the middle, the check and the record on the right, and a bar whose Finish takes the commit
// read here: a finish of any other commit is refused.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { Fragment, useEffect, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { api } from "../lib/api";
import { local } from "../lib/words";
import { actionWords, useRecordActions } from "../lib/recordWords";
import { Markdown } from "../lib/Markdown";
import { checkRecord, useVerified } from "../lib/record";
import { fileIdOf, MarkLines } from "./MarkLines";
import type { InFile, Mark } from "../lib/marks";
import { toast } from "../lib/toast";
import { countOfWork, Diff, filesWord, partsOf, shownPath, type DiffFile, type Size } from "./Diff";
import { FilePreview, previewOf } from "./Preview";
import { writtenOut } from "../lib/unseen";
import { saveWhole } from "./ChatFiles";
import { FinishBar, stillThere, type Offered } from "./FinishBar";
import { HowTested } from "./Tested";

export function ReviewPane({ id, v, diff, diffError, files, setLooked, show, words, actions, looked, cut = false, replies = false, toLines = null, onWent }: Offered & {
  id: number; v: any; diff: any; diffError: Error | null; files: DiffFile[]; setLooked: (head: string | null) => void; looked: string | null;
  // The last turn was cut by a restart or a Stop: its work is half done, and Finish is not the first thing offered.
  cut?: boolean;
  // Its lines can be marked and replied to; and the lines of a mark to show, until they were (`onWent`).
  replies?: boolean; toLines?: Mark | null; onWent: () => void;
}) {
  // The file the person reads. null: none chosen yet. "": they chose All files. Else a file's id.
  const [picked, setFile] = useState<string | null>(null);
  // With none chosen yet, the first file is open by itself when every file is one that has no lines to read (a Word
  // document, a workbook, a picture) but is drawn on its own: the diff of zipped files says nothing. So is the one file
  // of a quick chat, which has nothing to compare or finish.
  const drawn = files.length > 0 && files.every((f) => f.binary && previewOf(f.path));
  const file = picked === null ? (drawn || (v.chat && files.length === 1) ? files[0].id : null) : picked || null;
  // What the person reads is what Finish takes.
  useEffect(() => { if (diff) setLooked(diff.head || null); }, [diff, setLooked]);
  // It stays the one read when a turn ends, unless the change does not have it any more: there are no files at all while the
  // new change is on its way.
  useEffect(() => { if (picked && diff && !files.some((f) => f.id === picked)) setFile(null); }, [files, picked, diff]);
  useEffect(() => {
    if (!toLines || toLines.at.kind === "answer" || !diff) return;
    const its = fileIdOf(toLines.at);
    if (files.some((f) => f.id === its)) return setFile(its);
    toast(`${toLines.at.path} is no longer part of the change.`, true);
    onWent();
  }, [toLines, diff, files]); // eslint-disable-line react-hooks/exhaustive-deps
  const size: Size = {
    files: countOfWork(diff),
    add: files.reduce((n, f) => n + f.add, 0),
    del: files.reduce((n, f) => n + f.del, 0),
  };
  const top = (
    <div key="top" className="rv-top">
      <Summary v={v} ready={!!diff} />
      <Edited files={files} size={size} ready={!!diff} setFile={setFile} />
    </div>
  );
  const bar = <FinishBar key="bar" id={id} v={v} diff={diff} diffError={diffError} size={size} looked={looked} cut={cut} offered={{ show, words, actions }} />;
  const grid = <Grid key="grid" id={id} v={v} diff={diff} files={files} file={file} size={size} setFile={setFile} replies={replies} toLines={toLines} onWent={onWent} />;
  // A file drawn on its own (a document, a workbook) is what the person came to look at, so it stands first; lines of
  // code are read after the summary. The keys keep each part's own state when the order changes.
  const docFirst = drawn && !v.chat;
  return (
    <section id="pane-changes" className="review-screen">
      {docFirst ? [grid, bar, top] : [top, bar, grid]}
    </section>
  );
}

function Grid({ id, v, diff, files, file, size, setFile, replies, toLines, onWent }: {
  id: number; v: any; diff: any; files: DiffFile[]; file: string | null; size: Size; setFile: (path: string | null) => void;
  replies: boolean; toLines: Mark | null; onWent: () => void;
}) {
  return (
    <div className="rv-grid">
      <FileList own={v.project.name} files={files} count={size.files} file={file} setFile={setFile} />
      <ShownChange id={id} diff={diff} files={files} file={file} chat={!!v.chat} replies={replies} toLines={toLines} onWent={onWent} />
      <div className="box rv-review">
        {/* A quick chat has files to read, and no check of them. */}
        {v.chat ? null : <HowTested v={v} head={diff?.head} />}
        <RecordOfTask id={id} />
      </div>
    </div>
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
function Edited({ files, size, ready, setFile }: { files: DiffFile[]; size: Size; ready: boolean; setFile: (path: string | null) => void }) {
  // A name is a way to open that file in Review.
  const line = (f: DiffFile) => (f.binary ? shownPath(f) : `${shownPath(f)} +${f.add}${f.del ? ` −${f.del}` : ""}`);
  const open = (f: DiffFile) => <button type="button" className="link" data-short={f.id} onClick={() => {
    setFile(f.id);
    requestAnimationFrame(() => document.querySelector(".rv-diff")?.scrollIntoView({ block: "start" }));
  }}>{line(f)}</button>;
  return (
    <div className="box rv-edited">
      <div><b id="rv-count">{ready ? `Edited ${filesWord(size.files)}` : ""}</b> <span id="rv-lines" className="mono small">{ready && files.some((f) => !f.binary) ? <Lines add={size.add} del={size.del} spaced /> : null}</span></div>
      <div id="rv-short" className="mono small">{files.slice(0, 2).map((f) => <div key={f.id}>{open(f)}</div>)}{files.length > 2 ? (
        <div className="dim"><button type="button" className="link" onClick={() => document.getElementById("rv-files")?.scrollIntoView({ block: "center" })}>{`+${files.length - 2} more`}</button></div>
      ) : null}</div>
    </div>
  );
}

function Lines({ add, del, spaced = false }: { add: number; del: number; spaced?: boolean }) {
  return <><span className="add">{`+${add}`}</span>{spaced ? " " : null}<span className="del">{`−${del}`}</span></>;
}

function FileList({ own, files, count, file, setFile }: { own: string; files: DiffFile[]; count: number; file: string | null; setFile: (path: string | null) => void }) {
  return (
    <div className="box rv-files">
      <h4 className="sec">Changes · <span id="rv-n">{String(count)}</span></h4>
      <div id="rv-files">
        <button className={`rf ${file ? "" : "on"}`} type="button" onClick={() => setFile("")}><span className="p">All files</span></button>
        {files.map((f, i) => (
          <Fragment key={f.id}>
            {/* Of a task that changes several projects: whose files come now. */}
            {files.some((x) => x.of) && (!i || files[i - 1].of?.id !== f.of?.id) ? <div className="rv-of dim small" data-project={f.of?.id ?? "own"}>{f.of?.name ?? own}</div> : null}
            <button className={`rf ${file === f.id ? "on" : ""}`} type="button" title={shownPath(f)} data-file={f.id} onClick={() => setFile(f.id)}>
              <span className="p">{writtenOut(f.path, true)}</span>{f.binary ? null : <Lines add={f.add} del={f.del} />}
            </button>
          </Fragment>
        ))}
      </div>
    </div>
  );
}

/** The change itself. A file that has a preview (Markdown, a table, a picture) shows it first; its diff is one press
 *  away. Every file of a quick chat (`chat`) does. One that is there still can be saved. */
function ShownChange({ id, diff, files, file, chat, replies, toLines, onWent }: {
  id: number; diff: any; files: DiffFile[]; file: string | null; chat: boolean; replies: boolean; toLines: Mark | null; onWent: () => void;
}) {
  const [raw, setRaw] = useState(false);
  // Lines are shown in the diff, words and cells in the file as it is drawn.
  useEffect(() => { if (toLines) setRaw(toLines.at.kind === "lines"); }, [toLines]);
  const headOf = (f: DiffFile): string => (f.of ? partsOf(diff).find((p) => p.project_id === f.of?.id)?.head : diff?.head) ?? "";
  const one = file ? files.find((f) => f.id === file) : undefined;
  // The diff of the project it is in: the task's own, or another that the task changes too.
  const its = one?.of ? partsOf(diff).find((p) => p.project_id === one.of?.id) : diff;
  const of = { task: id, project: one?.of?.id };
  const previewed = one && (chat || previewOf(one.path)) && its?.head ? one.path : null;
  const saved = one && its?.head && stillThere(its).includes(one.path) ? one.path : null;
  const inWords = toLines && file && toLines.at.kind !== "answer" && toLines.at.kind !== "lines" && fileIdOf(toLines.at as InFile) === file ? toLines : null;
  // Its file is open and is no longer one that is drawn.
  useEffect(() => { if (inWords && !previewed) onWent(); }, [inWords, previewed]); // eslint-disable-line react-hooks/exhaustive-deps
  const marks = previewed && (replies || inWords) ? {
    task: id, replies, onWent, to: inWords,
    file: { path: previewed, ...(one?.of ? { project: one.of.id, of: one.of.name } : {}), commit: its.head },
  } : undefined;
  return (
    <div className="box rv-diff">
      <div className="rv-diff-head"><span id="rv-file" className="mono">{files.length ? (one ? shownPath(one) : filesWord(files.length)) : ""}</span>
        {previewed ? <PreviewOrDiff raw={raw} setRaw={setRaw} /> : null}
        {saved ? <button id="rv-save" type="button" title="Save this file on the device you are at" onClick={() => void saveWhole(of, saved, its.head)}>Save</button> : null}
        <span id="rv-cut" className="dim small">{[diff, ...partsOf(diff)].some((d) => d?.cut) ? "the patch is cut for length" : ""}</span></div>
      {previewed && !raw ? <FilePreview key={file} of={of} path={previewed} head={its.head} marks={marks} />
        : diff ? (replies && files.length || toLines ? <MarkLines task={id} files={files} file={file} commitOf={headOf} replies={replies} toLines={toLines} onWent={onWent} /> : <Diff files={files} file={file} />)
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
  const newest = useQuery<any>({ queryKey: ["task", id, "record6"], queryFn: () => api("GET", `/api/record?task=${id}&limit=6`) });
  const check = useVerified(), verified = check.data;
  const checksOut = verified ? (verified.ok ? "chain checks out" : "the record does NOT check out") : "";
  // A read that failed says nothing of the record: what could not be read, and why, stands in its place.
  const unread = (what: string, e: Error) => <div className="spaced">{`${what} could not be read: ${e.message}`}</div>;
  const again = () => { if (newest.isError) void newest.refetch(); if (check.isError) void checkRecord(); };
  return (
    <>
      <h4 className="rv-h spaced" id="rv-record-title">Record for this task</h4>
      <div id="rv-record" className="mono small">
        {newest.isError ? unread("The newest steps", newest.error)
          : (newest.data?.entries ?? []).map((e: any) => <div key={e.seq} data-action={e.action}>{`#${e.seq} ${local(actionWords(e))}`}</div>)}
        {check.isError ? unread("Whether the record checks out", check.error) : <div className={`spaced ${verified?.ok ? "add" : "del"}`}>{checksOut}</div>}
        {newest.isError || check.isError ? <button className="spaced" type="button" onClick={again}>Try again</button> : null}
      </div>
    </>
  );
}
