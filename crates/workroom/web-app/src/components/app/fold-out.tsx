import type { ReactNode } from "react";
import { cn } from "@/lib/utils";

/** What only some readers need (a command, a file's place), behind a quiet line that folds out: "For the terminal". */
export function FoldOut({ id, label, className, children }: { id?: string; label: string; className?: string; children: ReactNode }) {
  return (
    <details id={id} className={cn("min-w-0 text-left text-xs text-muted-foreground", className)}>
      <summary className="w-fit cursor-pointer rounded py-3 hover:text-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring">{label}</summary>
      <div className="grid gap-2 pb-2">{children}</div>
    </details>
  );
}
