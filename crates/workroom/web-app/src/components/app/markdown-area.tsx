// A box for text that agents are told and that may be Markdown (instructions, standing notes, a prompt): written as plain
// text, and shown formatted on a press of the button under it, so the person reads it as headings and lists, not marks.
import { useState, type ComponentProps } from "react";
import { Eye, PenLine } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Textarea } from "@/components/ui/textarea";
import { MarkdownFile } from "@/lib/Markdown";

/** `file`: what is written is kept as a file and shown as one, so lines kept to a width run on in the look as they do there. */
export function MarkdownArea({ id, value, file, ...props }: Omit<ComponentProps<typeof Textarea>, "id" | "value"> & { id: string; value: string; file?: boolean }) {
  const [seeing, setSeeing] = useState(false);
  // Nothing written has nothing to show: when the text is emptied from outside the box is back, and stays.
  if (seeing && !value.trim()) setSeeing(false);
  return (
    <div className="grid min-w-0 gap-1">
      {/* The box stays where it is, hidden, so what was typed can still be undone after a look. */}
      <Textarea {...props} id={id} value={value} hidden={seeing} />
      {seeing ? <div role="region" aria-label="The text, formatted" tabIndex={0} data-slot="md-area" data-shown={id}
        className="max-h-[60dvh] min-h-16 overflow-y-auto overscroll-contain rounded-lg border border-solid border-border bg-muted/40 px-3 py-2.5 text-sm outline-none focus-visible:ring-2 focus-visible:ring-ring">
        <MarkdownFile text={value} typed={!file} />
      </div> : null}
      {value.trim() ? <Button type="button" variant="ghost" size="sm" data-look={id} className="wb-press h-8 justify-self-start rounded-full px-3 text-xs text-muted-foreground"
        onClick={() => setSeeing(!seeing)}>{seeing ? <><PenLine />Back to writing</> : <><Eye />See it formatted</>}</Button> : null}
    </div>
  );
}
