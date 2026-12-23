// seconds: 29
// Every place of the page at the window widths from 769 to 900 px: layout-check.mjs, which says what it checks.
//   node pages-layout-tablet.mjs WORKROOM [PICTURE-FOLDER]
process.env.LAYOUT_PART = "tablet";
await import("./layout-check.mjs");
