// seconds: 26
// fits: crates/workroom/src/engine/archive.rs crates/workroom/src/engine/chats.rs crates/workroom/src/folders.rs
// Finding a project's folder, one request after another, Discard and Archive, a named agent's task, "always allow" for a
// project, quick chats, the sign-in page and the setup link. The third section of the walk in page.mjs.
//   node pages-more-tasks.mjs WORKROOM [PICTURE-FOLDER]
process.env.PAGE_PART = "more-tasks";
await import("./page.mjs");
