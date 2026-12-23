// seconds: 26
// Every place of the page at the window widths wider than 1280 px: layout-check.mjs, which says what it checks.
//   node pages-layout-wide.mjs WORKROOM [PICTURE-FOLDER]
process.env.LAYOUT_PART = "wide";
await import("./layout-check.mjs");
