// seconds: 35
// Every page beside a task's conversation, in windows wider than 1280 px: layout-check.mjs, which says what it checks.
//   node pages-layout-beside-wide.mjs WORKROOM [PICTURE-FOLDER]
process.env.LAYOUT_PART = "beside-wide";
await import("./layout-check.mjs");
