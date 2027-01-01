// seconds: 25
// fits: crates/workroom/src/engine/budgets.rs crates/workroom/web-app/src/pages/Usage.tsx crates/workroom/web-app/src/pages/budgetRules.ts crates/workroom/web-app/src/pages/Tools.tsx
// The Usage and budgets page and the Tools page: the third section of pages-accounts.mjs, which says what it checks.
//   node pages-usage-tools.mjs WORKROOM [PICTURE-FOLDER]
process.env.ACCOUNTS_PART = "usage-tools";
await import("./pages-accounts.mjs");
