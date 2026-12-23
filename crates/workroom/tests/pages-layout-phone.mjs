// seconds: 30
// Every place of the page at the window widths up to 600 px: layout-check.mjs, which says what it checks.
//   node pages-layout-phone.mjs WORKROOM [PICTURE-FOLDER]
process.env.LAYOUT_PART = "phone";
await import("./layout-check.mjs");
