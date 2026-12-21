// The search box of a settings window, as the design kit's settings nav has it, and what shows when nothing is found.
import { Search, SearchX } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { EmptyState } from "@/components/workbench/empty-state";

// `found`: how many settings the words found, said to a screen reader and beside the box; null while nothing is typed.
export function SettingsSearch({ id, label, value, onChange, found }: { id: string; label: string; value: string; onChange: (v: string) => void; found: number | null }) {
  return (
    <div className="flex items-center gap-3 border-b border-border px-[18px] py-2.5">
      <label className="relative min-w-0 flex-1">
        <span className="sr-only">{label}</span>
        <Search className="pointer-events-none absolute left-2.5 top-1/2 size-4 -translate-y-1/2 text-muted-foreground" aria-hidden />
        <Input id={id} type="search" value={value} onChange={(e) => onChange(e.target.value)} placeholder={label} autoComplete="off" spellCheck={false} className="h-9 w-full bg-background pl-8"
          // Escape takes the words out first; pressed again, it closes the window (shell/Shell).
          onKeyDown={(e) => { if (e.key === "Escape" && value) { e.preventDefault(); onChange(""); } }} />
      </label>
      <span id={`${id}-found`} role="status" className="flex-none text-xs text-muted-foreground wb-num">{found === null ? "" : `${found} found`}</span>
    </div>
  );
}

export function NothingFound({ id, typed, body, clear }: { id: string; typed: string; body: string; clear: () => void }) {
  return (
    <div id={id}>
      <EmptyState icon={<SearchX className="size-5" />} title={`No setting matches “${typed.trim()}”`} body={body}
        action={<Button type="button" variant="outline" className="wb-press rounded-full" onClick={clear}>Clear the search</Button>} />
    </div>
  );
}
