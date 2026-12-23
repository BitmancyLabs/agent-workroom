// seconds: 30
// Every place of the page at the window widths from 601 to 768 px: layout-check.mjs, which says what it checks.
//   node pages-layout-narrow.mjs WORKROOM [PICTURE-FOLDER]
process.env.LAYOUT_PART = "narrow";
await import("./layout-check.mjs");
