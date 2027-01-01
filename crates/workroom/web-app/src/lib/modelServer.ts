// Whether two addresses name one model server, and the name an account of a picked model gets. The part of an
// account's form that is about a model server (pages/model-servers.tsx) and the form's rules (lib/accountForm.ts)
// both use it.
/** Whether two addresses, as typed or in full, name one server. How it is spoken to counts only where both say it, and so
 *  does the port with "port left out". With "any port" it is the computer that counts, but for this one's own address,
 *  where a port may lead to another. */
export function sameServer(a: string, b: string, loose?: "port left out" | "any port"): boolean {
  const [one, other] = [a, b].map((url) => {
    const [, scheme, place = ""] = /^(?:(https?):\/\/)?([^/]*)/.exec(url.trim().toLowerCase())!;
    const [host, port] = place.split(":");
    return { scheme, host, port: port || (scheme === "https" ? "443" : scheme ? "80" : "") };
  }) as [{ scheme?: string; host?: string; port: string }, { scheme?: string; host?: string; port: string }];
  return one.host === other.host && (one.port === other.port || (!!loose && !(one.port && other.port)) || (loose === "any port" && !HERE.test(one.host ?? ""))) && (!one.scheme || !other.scheme || one.scheme === other.scheme);
}
// The names a computer has for itself.
const HERE = /^(localhost|127(\.\d+){3})$/;
const hostPort = (url: string) => { const [host, port] = url.replace(/^https?:\/\//, "").split(":"); return [host, port ?? (url.startsWith("https:") ? "443" : "80")]; };

// The most characters an account's name may have (crates/agent/src/accounts.rs).
const MOST = 60;
// A name in at most `most` characters: one that is longer loses its middle, as its end often says which one it is.
const cut = (name: string, most: number) => {
  if (name.length <= most) return name;
  const end = Math.floor((most - 1) / 2);
  return `${name.slice(0, most - 1 - end)}…${name.slice(-end)}`;
};
/** A name for an account of a picked model, which an account can always have. One that another account has already
 *  (`taken`) says which server it is of too, and is numbered when that is not enough. */
export function suggestedName(p: { base_url: string; model: string; program: string | null }, taken: string[]): string {
  const model = p.model.split("/").pop() || p.model;
  const has = new Set(taken.map((t) => t.toLowerCase()));
  const [host = "", port] = hostPort(p.base_url);
  const where = HERE.test(host) ? "this machine" : host;
  const name = (end: string) => {
    const whole = `${model} on ${where}${end}`;
    return whole.length <= MOST ? whole : `${cut(model, MOST - end.length)}${end}`;
  };
  const ends = ["", ...(p.program ? [` (${p.program})`] : []), ` (${port})`];
  for (const end of ends) if (!has.has(name(end).toLowerCase())) return name(end);
  for (let n = 2; ; n++) { const one = name(` (${port}, ${n})`); if (!has.has(one.toLowerCase())) return one; }
}
