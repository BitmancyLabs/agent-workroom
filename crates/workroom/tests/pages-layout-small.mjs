// seconds: 20
// Every place of the page at the window widths from 901 to 1100 px: layout-check.mjs, which says what it checks.
//   node pages-layout-small.mjs WORKROOM [PICTURE-FOLDER]
process.env.LAYOUT_PART = "small";
await import("./layout-check.mjs");
