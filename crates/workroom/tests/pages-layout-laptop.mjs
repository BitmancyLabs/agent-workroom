// seconds: 28
// Every place of the page at the window widths from 1101 to 1280 px: layout-check.mjs, which says what it checks.
//   node pages-layout-laptop.mjs WORKROOM [PICTURE-FOLDER]
process.env.LAYOUT_PART = "laptop";
await import("./layout-check.mjs");
