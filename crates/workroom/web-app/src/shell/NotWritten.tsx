// A line under the top bar while steps that happen are written down nowhere: neither the record nor the file where steps
// wait for it can be written, as when the disk is full. It is there until that is over. Steps that wait safely on the
// disk are said at the record's button only: they go in by themselves.
import { TriangleAlert } from "lucide-react";
import { useVerified } from "../lib/record";

export function NotWritten() {
  const waiting = useVerified().data?.waiting;
  if (!waiting?.only_in_memory) return null;
  return (
    <div id="record-not-written" role="alert" className="flex flex-none items-center gap-3 border-b bg-wb-s-red-bg px-4 py-2 text-sm">
      <TriangleAlert className="size-4 flex-none text-wb-s-red" aria-hidden="true" />
      <span className="min-w-0 flex-1 text-pretty wrap-anywhere">{waiting.words}</span>
    </div>
  );
}
