// seconds: 22
// fits: crates/workroom/src/engine/program_runs.rs crates/workroom/src/engine/copilot_login.rs crates/workroom/web-app/src/pages/program-run.tsx crates/workroom/web-app/src/pages/account-reported.tsx
// An agent program's own account on the Accounts page: its sign-in and update run from the page, how much of its plan is
// used, and a model server that does not answer or answers little: the second section of pages-accounts.mjs.
//   node pages-account-programs.mjs WORKROOM [PICTURE-FOLDER]
process.env.ACCOUNTS_PART = "account-programs";
await import("./pages-accounts.mjs");
