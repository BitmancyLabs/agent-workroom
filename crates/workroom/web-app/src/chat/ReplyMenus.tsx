// The reply box's bar menus: attach, mode, context, agent, model and thinking. Each is given only its part of the
// view and the actions it takes; the box keeps what they cannot have (the input, the file chooser field, which menu
// is open).
import { useState, type ReactNode } from "react";
import { Bot, Brain, Camera, Check, Cpu, Star } from "lucide-react";
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuSeparator, DropdownMenuTrigger } from "@/components/ui/dropdown-menu";
import { cn } from "@/lib/utils";
import { canCapture, pasteKeys, shortcutWords } from "./screenshot";
import { orderedModels } from "./replyRules";
import type { Bridge, Choice, View } from "./boxTypes";

// The bar's menus: one look with every other menu of the page (shadcn/ui's, on Base UI), opening above the box, on the
// popover's solid ground like the kit's Picker, so the conversation under it does not show through. Focus
// stays where it was when one closes, so the words being written keep it.
function Menu({ kind, trigger, children, open, setOpen, right, narrow }: { kind: string; trigger: ReactNode; children: ReactNode; open: string | null; setOpen: (k: string | null) => void; right?: boolean; narrow?: boolean }) {
  return (
    <DropdownMenu modal={false} open={open === kind} onOpenChange={(o) => setOpen(o ? kind : null)}>
      {trigger}
      <DropdownMenuContent id="cm-menu" data-menu={kind} side="top" align={right ? "end" : "start"} sideOffset={6} collisionPadding={8} finalFocus={false}
        className={cn("cm-menu bar-menu bg-popover max-h-[min(460px,var(--available-height))] p-1.5", narrow ? "w-[min(280px,calc(100vw-16px))]" : right ? "w-[min(340px,calc(100vw-16px))]" : "w-[min(420px,calc(100vw-16px))]")}>
        {children}
      </DropdownMenuContent>
    </DropdownMenu>
  );
}
// A heading, a note and a line between groups, as every menu of the page draws them.
const Head = ({ children }: { children: ReactNode }) => <div className="px-2 pt-1.5 pb-1 text-xs font-medium text-muted-foreground">{children}</div>;
const Foot = ({ children }: { children: ReactNode }) => <div className="px-2 pt-1.5 pb-1 text-xs text-muted-foreground">{children}</div>;
const ITEM = "items-start gap-2.5 px-2 py-2";
const Opt = ({ c, attr, onClick, star }: { c: Choice; attr: Record<string, string>; onClick: () => void; star?: ReactNode }) => (
  <DropdownMenuItem className={ITEM} disabled={c.disabled} onClick={onClick} {...attr}>
    {c.ico != null ? <span className="grid size-6 shrink-0 place-items-center rounded-md bg-muted font-mono text-xs text-muted-foreground" aria-hidden="true">{c.ico}</span> : null}
    <span className="min-w-0 flex-1"><span className="block truncate">{c.name}</span>{c.sub ? <span className="block text-xs text-muted-foreground">{c.sub}</span> : null}</span>
    {star}
    {c.on ? <Check className="mt-0.5 size-4 shrink-0 text-primary" aria-label="chosen" /> : c.inUse ? <span className="mt-0.5 shrink-0 text-xs text-muted-foreground">in use</span> : null}
  </DropdownMenuItem>
);

// Favourite models, kept in this browser: starred ones are listed first in the model menu.
const FAV_KEY = "workroom.models.favourite";
function readFavs(): string[] { try { const v = JSON.parse(localStorage.getItem(FAV_KEY) ?? "[]"); return Array.isArray(v) ? v.filter((x) => typeof x === "string") : []; } catch { return []; } }
function useFavs(): [string[], (value: string) => void] {
  const [favs, setFavs] = useState<string[]>(readFavs);
  const toggle = (value: string) => setFavs((now) => {
    const next = now.includes(value) ? now.filter((x) => x !== value) : [...now, value];
    try { localStorage.setItem(FAV_KEY, JSON.stringify(next)); } catch { /* private window: kept for this page only */ }
    return next;
  });
  return [favs, toggle];
}
// The star beside a model: pressed, it keeps the menu open and moves the model to the top.
function FavStar({ name, on, toggle }: { name: string; on: boolean; toggle: () => void }) {
  const stop = (e: { stopPropagation(): void; preventDefault(): void }) => { e.stopPropagation(); e.preventDefault(); };
  return (
    <span role="button" tabIndex={-1} data-star={on ? "on" : "off"} aria-pressed={on} aria-label={on ? `Take ${name} off favourites` : `Add ${name} to favourites`}
      title={on ? "Favourite: listed first. Press to take it off." : "Add to favourites: listed first"}
      className={cn("-my-1 grid size-7 shrink-0 place-items-center rounded-md transition-[color,opacity,background-color] duration-(--wb-dur-micro) hover:bg-foreground/10 motion-reduce:transition-none",
        on ? "text-primary" : "text-muted-foreground opacity-40 group-hover/dropdown-menu-item:opacity-100 group-data-highlighted/dropdown-menu-item:opacity-100")}
      onPointerDown={stop} onPointerUp={stop} onMouseUp={stop} onClick={(e) => { stop(e); toggle(); }}>
      <Star className={cn("size-4", on && "fill-current")} />
    </span>
  );
}
const Label = ({ ico, main, sub, short }: { ico?: string; main: string; sub?: string; short?: string }) => (
  <>{ico ? <span aria-hidden="true">{ico}</span> : null}<span className="lbl">{main}</span>{short ? <span className="lbl-s">{short}</span> : null}{sub ? <span className="sub">{sub}</span> : null}<span aria-hidden="true">▾</span></>
);
function Ring({ pct }: { pct: number | null }) {
  return (
    <svg viewBox="0 0 20 20" className="ctx-ring" aria-hidden="true">
      <circle cx="10" cy="10" r="8" className="track" pathLength={100} />
      <circle cx="10" cy="10" r="8" className="fill" pathLength={100} strokeDasharray={`${Math.max(0, Math.min(100, pct ?? 0))} 100`} />
    </svg>
  );
}

// One menu open at a time: `open` and `setOpen` stand in the box.
type Open = { open: string | null; setOpen: (k: string | null) => void };

export function PlusMenu({ plusDisabled, attachSub, open, setOpen, onFiles, onShot, onPoint }: { plusDisabled: boolean; attachSub: string } & Open & { onFiles: () => void; onShot: () => void; onPoint: () => void }) {
  return (
    <Menu kind="plus" open={open} setOpen={setOpen} trigger={
      <DropdownMenuTrigger id="cm-plus" className="cm-tb round" disabled={plusDisabled} aria-label="Attach a file or image, or point at a file" title="Attach or point at a file">+</DropdownMenuTrigger>}>
      <Head>Add to the message</Head>
      {/* It opens the box's own file chooser field (above), which stays when the menu closes. */}
      <DropdownMenuItem className={ITEM} data-attach="" onClick={onFiles}>
        <span className="grid size-6 shrink-0 place-items-center rounded-md bg-muted font-mono text-xs text-muted-foreground" aria-hidden="true">⇪</span>
        <span className="min-w-0 flex-1"><span className="block">Attach files or images</span><span className="block text-xs text-muted-foreground">{attachSub}</span></span>
      </DropdownMenuItem>
      <DropdownMenuItem className={ITEM} data-shot="" onClick={onShot}>
        <span className="grid size-6 shrink-0 place-items-center rounded-md bg-muted text-muted-foreground" aria-hidden="true"><Camera className="size-3.5" /></span>
        <span className="min-w-0 flex-1"><span className="block">Take a screenshot</span><span className="block text-xs text-muted-foreground">{canCapture() ? "A window, a tab or a whole screen, picked in your browser's dialog" : shortcutWords()}</span></span>
      </DropdownMenuItem>
      <Opt c={{ value: "at", ico: "@", name: "Point at a file in the work copy", sub: "The agent is told where it is; nothing is copied" }} attr={{ "data-point": "" }} onClick={onPoint} />
      <Foot>You can also paste a screenshot ({pasteKeys()}) or drop files into the box.</Foot>
    </Menu>
  );
}

export function ModeMenu({ mode, modeMenu, when, closed, bridge, open, setOpen }: { mode: View["mode"]; modeMenu: View["modeMenu"]; when: string; closed: boolean; bridge: Bridge } & Open) {
  return (
    <Menu kind="mode" open={open} setOpen={setOpen} trigger={
      <DropdownMenuTrigger id="cm-mode" className={`cm-tb ${mode.cls}${mode.short ? " has-short" : ""}`} disabled={closed} title={mode.title} aria-label={`Mode: ${mode.words}`}><Label ico={mode.ico} main={mode.words} short={mode.short} /></DropdownMenuTrigger>}>
      <Head>{modeMenu.head}</Head>
      {modeMenu.items.map((c) => <Opt key={c.value} c={c} attr={{ "data-mode": c.value }} onClick={() => bridge.config({ mode: c.value }, `${c.name}, ${when}.`)} />)}
    </Menu>
  );
}

export function CtxMenu({ ctx, closed, bridge, open, setOpen }: { ctx: NonNullable<View["ctx"]>; closed: boolean; bridge: Bridge } & Open) {
  return (
    <Menu kind="ctx" right open={open} setOpen={setOpen} trigger={
      <DropdownMenuTrigger id="cm-ctx" className={`cm-tb ctx ${ctx.cls}`} disabled={closed} title={ctx.title} aria-label={ctx.title}><Ring pct={ctx.bar} /><span className="lbl">{ctx.words}</span>{ctx.pct ? <span className="pct">{ctx.pct}</span> : null}</DropdownMenuTrigger>}>
      <Head>{ctx.head}</Head>
      <div className={`ctx-big wb-num ${ctx.level}`}>{ctx.big}{ctx.bigPct ? <b>{ctx.bigPct}</b> : null}</div>
      {ctx.bar != null ? <div className={`ctx-bar ${ctx.level}`}><i style={{ width: `${Math.min(100, ctx.bar)}%` }} /></div> : null}
      {ctx.foot.map((f) => <Foot key={f}>{f}</Foot>)}
      {ctx.compact != null ? <><DropdownMenuSeparator /><Opt c={{ value: "compact", name: "Compact the conversation", sub: ctx.compact, ico: "⇲" }} attr={{ "data-compact": "" }} onClick={() => void bridge.send("/compact", [])} /></> : null}
    </Menu>
  );
}

export function AgentMenu({ agent, bridge, open, setOpen }: { agent: View["agent"]; bridge: Bridge } & Open) {
  return (
    <Menu kind="agent" right open={open} setOpen={setOpen} trigger={
      <DropdownMenuTrigger id="cm-agent" className="cm-tb agent" title={agent.title} aria-label={`Agent: ${agent.main}`}>
        <Bot className="size-3.5 shrink-0" aria-hidden="true" /><Label main={agent.main} /></DropdownMenuTrigger>}>
      <Head>Run this task as</Head>
      {agent.items.map((c) => <Opt key={c.value} c={c} attr={{ "data-agent": c.value }} onClick={() => { if (!c.on) bridge.agent(c.value, c.name); }} />)}
      <Foot>{agent.foot}</Foot>
      <DropdownMenuSeparator />
      <Opt c={{ value: "accounts", ico: "+", name: "More agents and accounts…", sub: "Add one, or turn one on, on Accounts" }} attr={{ "data-accounts": "" }} onClick={() => bridge.accounts()} />
    </Menu>
  );
}

export function ModelMenu({ model, closed, modelMenu, when, agentMain, bridge, open, setOpen }: { model: View["model"]; closed: boolean; modelMenu: View["modelMenu"]; when: string; agentMain: string; bridge: Bridge } & Open) {
  const [favs, toggleFav] = useFavs();
  const models = orderedModels(modelMenu.items, favs);
  return (
    <Menu kind="model" right open={open} setOpen={setOpen} trigger={
      <DropdownMenuTrigger id="cm-model" className={`cm-tb${model.short ? " has-short" : ""}`} disabled={closed} title={model.title} aria-label={`Model: ${model.main} ${model.sub}`.trim()}><Cpu className="pic size-3.5 shrink-0" aria-hidden="true" /><Label main={model.main} sub={model.sub} short={model.short} /></DropdownMenuTrigger>}>
      <Head>{modelMenu.head}</Head>
      {models.map((c) => <Opt key={c.value || "default"} c={c} attr={{ "data-model": c.value }}
        star={c.value ? <FavStar name={c.name} on={favs.includes(c.value)} toggle={() => toggleFav(c.value)} /> : undefined}
        onClick={() => bridge.config({ model: c.value }, c.value ? `Model: ${c.name}, ${when}.` : `Model: the agent's default, ${when}.`)} />)}
      {modelMenu.note ? <Foot>{modelMenu.note}</Foot> : null}
      <DropdownMenuSeparator />
      {modelMenu.items.length > 2 ? <Foot>Star a model to keep it at the top of this list.</Foot> : null}
      {modelMenu.foot.map((f) => <Foot key={f}>{f}</Foot>)}
      {/* Opened once this menu has closed. */}
      <Opt c={{ value: "agent", ico: "⇄", name: "Another agent or account…", sub: `This task runs as ${agentMain}` }} attr={{ "data-other-agent": "" }} onClick={() => { setTimeout(() => setOpen("agent"), 0); }} />
    </Menu>
  );
}

export function EffortMenu({ effort, closed, efforts, when, bridge, open, setOpen }: { effort: NonNullable<View["effort"]>; closed: boolean; efforts: View["modelMenu"]["efforts"]; when: string; bridge: Bridge } & Open) {
  return (
    <Menu kind="effort" right narrow open={open} setOpen={setOpen} trigger={
      <DropdownMenuTrigger id="cm-effort" className="cm-tb effort" disabled={closed} title={effort.title} aria-label={effort.main}>
        <Brain className="size-3.5 shrink-0" aria-hidden="true" /><Label main={effort.main} /></DropdownMenuTrigger>}>
      <Head>Thinking · how hard the model works on each turn</Head>
      {efforts.map((e) => <Opt key={e.value || "default"} c={e} attr={{ "data-effort": e.value }}
        onClick={() => bridge.config({ effort: e.value }, e.value ? `Thinking: ${e.name}, ${when}.` : `Thinking: the agent's default, ${when}.`)} />)}
      {efforts.length ? <DropdownMenuSeparator /> : null}
      <Foot>{effort.why ?? "More thinking is slower and costs more. A change applies from the next turn."}</Foot>
    </Menu>
  );
}
