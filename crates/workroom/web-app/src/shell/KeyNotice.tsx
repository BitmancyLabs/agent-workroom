// The notice before a message that looks like it holds a key is sent (lib/keyNotice.ts), over whatever the message was
// written in. A native modal, as the sign-in cover is: a dialog under it does not take a press here for one outside it.
import { useLayoutEffect, useRef } from "react";
import { createPortal } from "react-dom";
import { Button } from "@/components/ui/button";
import { useKeyNotice, type KeyChoice } from "../lib/keyNotice";
import { hide } from "../lib/overlay";
import { go } from "../lib/route";
import { KEY_NOTICE } from "../lib/signin";

export function KeyNotice() {
  const up = useKeyNotice();
  return up && createPortal(<Notice up={up} />, document.body);
}

function Notice({ up }: { up: NonNullable<ReturnType<typeof useKeyNotice>> }) {
  const el = useRef<HTMLDialogElement>(null);
  useLayoutEffect(() => {
    const d = el.current!;
    d.showModal();
    d.querySelector<HTMLElement>("[value=out]")!.focus();
  }, []);
  // Each button closes it with its value (the browser's own part of a form in a dialog), Escape with none.
  const closed = () => {
    const said = el.current!.returnValue;
    up.done(said === "accounts" ? "" : said as KeyChoice);
    if (said === "accounts") { hide("task-dialog"); go("accounts"); }
  };
  return (
    <dialog ref={el} id={KEY_NOTICE} aria-labelledby="key-notice-title" aria-describedby="key-notice-words" onClose={closed}
      className="kit wb-lift m-auto w-[calc(100%-2rem)] max-w-md rounded-2xl border-0 bg-popover p-5 text-sm text-popover-foreground [&_h2]:m-0 [&_p]:m-0">
      <form method="dialog" className="grid gap-4">
        <h2 id="key-notice-title" className="font-display text-xl font-bold tracking-tight">Not sent yet</h2>
        <p id="key-notice-words">{up.words}</p>
        <p className="font-mono text-xs break-words text-muted-foreground">
          {up.at.found.map(({ key, file }) => `${file ? `${file}: ` : ""}${key.slice(0, 12)}…`).join(", ")}</p>
        {up.at.accounts && <p>Agent programs are signed in on <button className="link" value="accounts">Accounts</button>, not in a message.</p>}
        <div className="flex flex-wrap justify-end gap-2">
          <Button type="submit" variant="ghost" value="anyway" className="h-10 rounded-full px-4">Send it anyway</Button>
          <Button type="submit" value="out" className="wb-glow wb-press h-10 rounded-full px-5">Take it out</Button>
        </div>
      </form>
    </dialog>
  );
}
