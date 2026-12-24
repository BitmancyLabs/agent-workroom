import type { ReactNode } from "react";
import { cn } from "@/lib/utils";
import { PageHeader } from "@/components/workbench/page-header";

// A page of the kit's kind: its title, one sentence that says what it is for, and its actions, then its content. Every
// new page uses it, so a person always reads where they are and why it is there before anything else. A page that `fill`s
// takes the height its frame gives it (the frame must give one), for content that scrolls on its own under the head. A
// `wide` one takes the whole width too, for cards that fill it in columns. A `bare` one is its content alone, which has a
// head of its own (an open team chat in a narrow place): what was written in it stays when the place gets wider.
export function Page({ title, purpose, actions, fill, wide, bare, children }: { title: ReactNode; purpose: ReactNode; actions?: ReactNode; fill?: boolean; wide?: boolean; bare?: boolean; children?: ReactNode }) {
  return (
    <div className={bare ? "contents" : cn("mx-auto flex w-full flex-col gap-5", !wide && "max-w-6xl", fill ? "min-h-0 flex-1" : "pb-16")}>
      {/* (The kit keeps a title on one line in a wide window: in a narrow place there it has to wrap.) */}
      {!bare && <div className="[&_header>div]:shrink">
        <PageHeader title={title} actions={actions} />
        <p className="max-w-prose text-pretty text-sm text-muted-foreground">{purpose}</p>
      </div>}
      {children}
    </div>
  );
}
