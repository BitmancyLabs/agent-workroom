// seconds: 44
// fits: crates/workroom/web-app/src/chat/Composer.tsx crates/workroom/web-app/src/shell/viewport.ts
// While an agent works: its row in the conversation, the reply box with its menus, attachments and waiting messages, and
// all of it on phones of many sizes, with the keyboard up and down. The second section of the walk in page.mjs.
//   node pages-reply-box.mjs WORKROOM [PICTURE-FOLDER]
process.env.PAGE_PART = "reply-box";
await import("./page.mjs");
