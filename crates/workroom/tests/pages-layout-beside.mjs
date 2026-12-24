// seconds: 35
// Every page beside a task's conversation, in windows up to 1280 px wide: layout-check.mjs, which says what it checks.
//   node pages-layout-beside.mjs WORKROOM [PICTURE-FOLDER]
process.env.LAYOUT_PART = "beside";
await import("./layout-check.mjs");
