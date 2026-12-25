// A place the message replies to, above the reply box: its first words, and what is said about it. Pressed, it opens to
// change that, to go to the place, or to take it out.
import { useContext, useRef, useState } from "react";
import { AttachmentPrimitive, useAui } from "@assistant-ui/react";
import { Quote } from "lucide-react";
import { Remark } from "@/components/app/remark";
import { GoToMark, inShort, placeWords, type Mark } from "../lib/marks";

export function MarkChip({ mark, onRemark }: { mark: Mark; onRemark: (remark: string) => void }) {
  const aui = useAui();
  const go = useContext(GoToMark);
  const [open, setOpen] = useState(false);
  const chip = useRef<HTMLDivElement>(null);
  const words = inShort(mark);
  return (
    <AttachmentPrimitive.Root ref={chip} className="cm-chip mark" data-mark={mark.at.kind} title={[placeWords(mark), mark.words, mark.remark].filter(Boolean).join("\n\n")}>
      <button type="button" className="cm-mark" aria-haspopup="dialog" aria-expanded={open} onClick={() => setOpen(true)}
        aria-label={`Replies to “${words}”${mark.remark ? `: ${mark.remark}` : ""}. Open it`}>
        <Quote className="size-3.5 flex-none text-primary" aria-hidden /><span className="nm words">{words}</span>{mark.remark ? <span className="nm">{mark.remark}</span> : null}
      </button>
      <AttachmentPrimitive.Remove aria-label={`Take “${words}” off the message`}>×</AttachmentPrimitive.Remove>
      {open ? <Remark mark={mark} at={() => chip.current?.getBoundingClientRect()} onClose={() => setOpen(false)} onRemark={onRemark}
        onRemove={() => { setOpen(false); void aui.attachment.remove(); }} onGo={go && (() => { setOpen(false); go(mark); })} /> : null}
    </AttachmentPrimitive.Root>
  );
}
