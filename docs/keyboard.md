# The page's keys

**Settings, Keyboard** lists every key the page has; **Keyboard** in Ctrl K's list opens the same. Press a row's keys to
change them, or switch the key off. The choice is kept in this browser, not in the settings file: another computer has
its own. On a Mac, Ctrl is Cmd and Alt is Option.

| Keys | What they do |
| --- | --- |
| F2 | The next one that needs you: opens what has waited longest on you, in any project of the open organization; again, the one after it. Suggested tasks and notes come last |
| Shift F2 | Puts the cursor in the reply box |
| Ctrl Shift F2 | New task |
| Ctrl K | The box at the top: tasks, pages, commands, what was said |
| Ctrl B | Hides or shows the side column |
| Ctrl Alt B | Hides or shows a task's details |
| Ctrl F2 | Reply to the marked words: with words marked in an answer or a document, lines of a change, or cells of a table, opens the box for what you say about them |
| Up, in an empty reply box | Brings back your last message in this conversation. While a message waits to be sent, opens the last waiting one to change instead, so that none is sent twice |

Enter, Shift Enter, Ctrl Enter, Escape, `/`, `@` and the arrow keys do in a box or a list what they do everywhere. They
are listed, and stay as they are.

## The rules

- **No key does what cannot be undone.** There is none for Finish, Discard or Allow, and none is added.
- **A key that is a character** (one a person chose, such as N) does nothing while the cursor is in a field, a list or a
  menu. There it is the character.
- **AltGr types.** On Windows, AltGr reaches a page as Ctrl and Alt held together. Where a keyboard types a character so
  (Ctrl Alt B is `{` on a Hungarian, a Czech or a Croatian one), the character is typed and the key does nothing else.
- While a window is open over the page, the keys that move the page or the cursor do nothing.
- Refused, with why: keys another row has, keys needed for writing or for moving about the page (Enter, Tab, the arrows,
  Ctrl C and such), and those a browser keeps for itself (Ctrl T, Ctrl W, F5 and such).

## Why these

The defaults were compared with what Chrome, Edge, Firefox and Safari list for Windows, Mac and Linux, and with the lists
of NVDA, JAWS, VoiceOver, Narrator and Orca. Ctrl with a letter is nearly all taken by browsers. Ctrl Alt with a letter
types characters on many keyboards, and starts programs on Windows (Ctrl Alt N starts NVDA). A single letter is a command
of a screen reader. Of the function keys, F1, F3 to F7 and F9 to F12 belong to a browser, and F8 to JAWS. That leaves F2,
which none of them uses without a modifier of its own; Control F2 is the menu bar on a Mac, where Workroom's Ctrl is Cmd.
The keys around F2 are for what a person does with a task, so replying to marked words is Ctrl F2; some Linux desktops change to
their second workspace with it, and a person there gives the row another key. On many laptops the function keys need Fn.

Ctrl K, Ctrl B and Ctrl Alt B are older than this list and stay, though browsers have uses for them (a search in the
address bar, the bookmarks): the page takes them while it has the keyboard.

## For a change

All keys are in `web-app/src/lib/keys.ts` (in `crates/workroom`): the code hears them with `useKey`, and Settings, Ctrl K
and the buttons' titles read their words there. A key goes into `KEYS`, or into `FIXED` when it can never change.
`tests/checks/test_page_keys.py` refuses one that is heard anywhere else.
