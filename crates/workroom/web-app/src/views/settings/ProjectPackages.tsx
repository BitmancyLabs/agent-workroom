/* eslint-disable @typescript-eslint/no-explicit-any */
import { useEffect, useState } from "react";
import { api } from "../../lib/api";
import { newest } from "../../lib/newest";
import { rel } from "../../lib/time";
import { toast } from "../../lib/toast";

// The Python packages the project's lists pin, downloaded once by Workroom so that agents, the setup command, checks and
// a workflow's commands, which have no network, install them from there (`engine/packages.rs`). Shown only for a project
// with such a list.
export function ProjectPackages({ p, tools, onSettings }: { p: any; tools?: any; onSettings?: (v: any) => void }) {
  const [got, setGot] = useState<any>(null);
  const [busy, setBusy] = useState(false);
  const [reads] = useState(newest);
  // Another project may be shown before the one before it is answered.
  const load = () => reads.read(() => api("GET", `/api/projects/${p.id}/packages`).catch(() => null), setGot);
  useEffect(() => { void load(); }, [p.id]);
  if (!got || !got.lists?.length) return null;
  const d = got.downloaded;
  const gap = got.gap;
  const failed = got.failed;
  const get = async () => {
    setBusy(true);
    try {
      const r = await api("POST", `/api/projects/${p.id}/packages`, {});
      setGot(r);
      toast(`Downloaded ${r.downloaded?.count ?? ""} files. Agents use them from their next turn; the setup command, checks and a workflow's commands, the next time they run.`);
    } catch { await load(); }
    setBusy(false);
  };
  // Show agents the newer Python this computer has: its folder added to the project's tool folders.
  const showPython = async () => {
    // Shown outside the settings panel (a project's Settings tab), the project's list is read first, so it is added to.
    setBusy(true);
    try {
      const row = tools ?? (await api("GET", `/api/projects/${p.id}/settings`)).settings?.find((r: any) => r.key === "agent.tools");
      const shown = row ? (row.value ?? row.every_project ?? "") : "";
      const items = /^(none|nothing)$/i.test(shown) ? [] : String(shown).split(":").map((x) => x.trim()).filter(Boolean);
      onSettings?.(await api("POST", `/api/projects/${p.id}/settings`, { key: "agent.tools", value: [...items, gap.found.folder].join(":") }));
      await load();
      toast(`Agents of this project now have Python ${gap.found.version}.`);
    } catch (e) { toast((e as Error).message, true); }
    setBusy(false);
  };
  const size = d ? (d.bytes >= 1048576 ? `${(d.bytes / 1048576).toFixed(1)} MB` : `${Math.ceil(d.bytes / 1024)} KB`) : "";
  const named: { list: string; packages: { name: string; version: string }[] }[] = got.named ?? [];
  const count = (n: number) => `${n} ${n === 1 ? "package" : "packages"}`;
  return (
    <section className="settings-sec" data-section="packages" id="ps-packages"><h3 className="text-balance">Python packages</h3>
      <p className="dim small">Agents, the setup command, checks and a workflow's commands have no network to download the packages this project needs, so Workroom can download them once, on this computer: exactly the versions its lists name, as ready-made files, checked against the lists. Nothing of the project runs. All of them then install the packages from there.</p>
      <p className="small" id="ps-packages-what">{`It would download ${named.map((n) => `${count(n.packages.length)} from ${n.list}`).join(" and ")}${got.python && !gap ? `, for Python ${got.python.version}, the one agents have` : ""}.`}</p>
      <details id="ps-packages-list" className="small"><summary>Which packages</summary>
        {named.map((n) => <div key={n.list}><div className="dim">{n.list}</div><ul className="mono">{n.packages.map((x) => <li key={x.name}>{x.version ? `${x.name} ${x.version}` : x.name}</li>)}</ul></div>)}
      </details>
      {gap ? <div className="banner info small" id="ps-packages-gap" role="status">
        <p>{`${gap.words} Packages downloaded for that Python would not fit the project.`}</p>
        {gap.found ? <div className="row spaced"><span className="grow">{`Python ${gap.found.version} is on this computer.`}</span>
          <button id="ps-packages-python" type="button" disabled={busy} onClick={() => void showPython()}>{`Show Python ${gap.found.version} to agents`}</button></div>
          : <p>{`Install Python ${gap.needs} or newer, then add its folder to Tool folders below.`}</p>}
      </div> : null}
      <div className="row spaced"><span className="grow small" id="ps-packages-said">{d ? `Downloaded${d.about?.when ? ` ${rel(d.about.when)}` : ""}: ${d.count} ${d.count === 1 ? "file" : "files"}, ${size}${d.about?.python ? `, for Python ${d.about.python}` : ""}. Agents, the setup command, checks and a workflow's commands install from them. Download again only after the lists change.` : "Not downloaded yet."}</span>
        <button id="ps-packages-get" type="button" disabled={busy || !!gap} onClick={() => void get()}>{busy ? "Working…" : d ? "Download again" : "Download packages"}</button></div>
      {d?.about?.left_out?.length ? <p className="small" id="ps-packages-left">{`Not downloaded: ${d.about.left_out.join(" ")}`}</p> : null}
      {failed && !busy && !gap ? <div id="ps-packages-failed" role="alert">
        <p className="del small">{`The last download did not work. ${failed.said}${d ? " The files downloaded before are kept." : ""}`}</p>
        {failed.details ? <details className="small"><summary>Details</summary><pre className="mono" style={{ maxHeight: 240, overflow: "auto" }}>{failed.details}</pre></details> : null}
      </div> : null}
    </section>
  );
}
