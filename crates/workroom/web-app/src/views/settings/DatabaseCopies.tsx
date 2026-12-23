import { dateTime } from "../../lib/time";

type Copy = { name: string; ts: number; bytes: number; aside: boolean };
type Copies = { folder: string; copies: Copy[] };

export const COPIES_WORDS = "Copies before an update database copy put back go back earlier version";

const size = (bytes: number) => (bytes < 1 << 20 ? "under 1 MB" : `${(bytes / (1 << 20)).toFixed(0)} MB`);

/** The copies of Workroom's own data that it made before a new version changed it: where they are, from when, and how to
 * go back to one. Going back is done in a terminal, because Workroom has to be stopped for it. */
export function DatabaseCopies({ made }: { made?: Copies }) {
  if (!made) return null;
  return (
    <div id="settings-copies">
      <div className="setting-label spaced">Copies before an update</div>
      <div className="setting-help">When a new version has to change how Workroom keeps its data, it makes a copy first. The newest two are kept, on this computer. They are not the daily backups.</div>
      {made.copies.length === 0 ? <div className="small">None yet: no new version has had to change it.</div> : <>
        {made.copies.map((c) => (
          <div key={c.name} className="small" data-copy={c.name}>
            <div>{dateTime(c.ts)}, {size(c.bytes)}{c.aside ? ", put aside when an earlier copy was put back" : ""}</div>
            <div className="mono dim [overflow-wrap:anywhere]">{c.name}</div>
          </div>
        ))}
        <div className="setting-help">They are in <span className="mono [overflow-wrap:anywhere]">{made.folder}</span>. To go back to one, stop Workroom and run <code>workroom database put-back NAME</code> in a terminal. It first says what would be lost, and changes nothing until you confirm.</div>
      </>}
    </div>
  );
}
