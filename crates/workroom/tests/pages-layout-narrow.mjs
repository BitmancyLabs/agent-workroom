// seconds: 62
// Every place of the page at the window widths up to 900 px wide: layout-check.mjs, which says what it checks.
//   node pages-layout-narrow.mjs WORKROOM [PICTURE-FOLDER]
process.env.LAYOUT_PART = "narrow";
await import("./layout-check.mjs");
