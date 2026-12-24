// The cursor in the reply box, from anywhere on the page: a task's, a quick chat's or a team chat's.
import { putAside } from "./beside";
import { getBeside } from "./route";
import { toast } from "./toast";

const BOX = "#composer [contenteditable=true], #room-text";

/** With a conversation beside another, the box of the one the person is in, else the first one. */
export function toReplyBox() {
  const boxes = [...document.querySelectorAll<HTMLElement>(BOX)].filter((el) => el.checkVisibility());
  const free = boxes.filter((el) => !el.closest("[inert]"));
  const within = document.activeElement?.closest("[data-place]");
  const box = free.find((el) => within?.contains(el)) ?? free[0];
  if (box) {
    // The details lie over the conversation where the page is narrow: a click beside them closes them.
    box.closest<HTMLElement>(".task-frame.info-open")?.click();
    box.focus();
    return;
  }
  // The page beside lies over the conversation, as on a narrow window: put aside, the conversation is there again.
  if (boxes.length && getBeside() && !getBeside()!.aside) {
    window.addEventListener("hashchange", () => setTimeout(toReplyBox), { once: true });
    putAside();
    return;
  }
  toast("There is no conversation open to write in.");
}
