// The words of a step that calls one of Workroom's own tools (docs/messages.md): what it did, and what it is doing.
// Every kind of agent names them mcp__workroom__TOOL.
const WORDS: Record<string, [done: string, doing: string]> = {
  run_check: ["Asked for a check of its work", "checking its work"],
  wait_for: ["Waited for something it had asked for", "waiting for something it asked for"],
  ask_user: ["Asked you a question", "asking you a question"],
  ask_for_folder: ["Asked for a folder", "asking for a folder"],
  list_peers: ["Looked at the items it can message", "looking at the items it can message"],
  read_messages: ["Read its messages", "reading its messages"],
  list_sessions: ["Looked at other conversations", "looking at other conversations"],
  search_sessions: ["Searched other conversations", "searching other conversations"],
  read_session: ["Read another conversation", "reading another conversation"],
  memory_list: ["Looked at the notes it keeps", "looking at its notes"],
  memory_read: ["Read a note it keeps", "reading a note"],
  memory_write: ["Wrote a note to keep", "writing a note"],
  memory_delete: ["Deleted a note", "deleting a note"],
  project_files: ["Looked at the project's files", "looking at the project's files"],
  project_file_read: ["Read a file of the project's", "reading a file of the project's"],
  project_file_save: ["Saved a file to the project", "saving a file to the project"],
  project_status: ["Looked at how the project is doing", "looking at how the project is doing"],
  task_summary: ["Read a task's summary", "reading a task's summary"],
  propose_task: ["Suggested a task", "suggesting a task"],
  pull_request_text: ["Wrote what its pull request says", "writing what its pull request says"],
  suggest_note: ["Made a suggestion about its notes", "making a suggestion about its notes"],
  suggest_skill: ["Made a suggestion about its skills", "making a suggestion about its skills"],
  read_skill: ["Opened a skill", "opening a skill"],
  agent_notes: ["Looked at the notes and skills of its organization's agents", "looking at the notes and skills of its organization's agents"],
  start_task: ["Started a task", "starting a task"],
  restart_task: ["Started a task again", "starting a task again"],
  send_back_task: ["Sent a task back", "sending a task back"],
  end_task: ["Closed a task that changed no file", "closing a task that changed no file"],
  bring_in_newest: ["Brought in the newest work", "bringing in the newest work"],
  web_search: ["Searched the web", "searching the web"],
  read_web_page: ["Read a web page", "reading a web page"],
  read_office_file: ["Read a Word or Excel file", "reading a Word or Excel file"],
  make_word_file: ["Made a Word document", "making a Word document"],
  make_excel_file: ["Made an Excel workbook", "making an Excel workbook"],
};
// The tools whose words name the file, page or search they were asked for: the input that holds it, and the two verbs.
// Not a call without it (one that was refused as wrong).
const NAMED: Record<string, [input: string, done: string, doing: string]> = {
  read_office_file: ["path", "Read", "reading"],
  project_file_read: ["name", "Read", "reading"],
  project_file_save: ["path", "Saved to the project:", "saving to the project:"],
  make_word_file: ["path", "Made", "making"],
  make_excel_file: ["path", "Made", "making"],
  read_web_page: ["url", "Read", "reading"],
  read_skill: ["name", "Opened the skill", "opening the skill"],
};
const CATS: Record<string, string> = { run_check: "run", web_search: "web", read_web_page: "web", make_word_file: "edit", make_excel_file: "edit", read_office_file: "read", project_file_read: "read" };

export function ownToolWords(name: string | undefined, input: any): { done: string; doing: string; cat: string; same?: string } | null {
  // Antigravity CLI says "MCP Tool run_check".
  const tool = name?.match(/^(?:mcp__workroom__|MCP Tool (?=(?:run_check|wait_for)$))(\w+)$/)?.[1] ?? "";
  // To another project: it is asked for, and goes only when the person allows it.
  if (tool === "send_message" && typeof input?.project === "string" && input.project.trim() && !input.to) return { done: `Asked to send a message to another project, “${input.project.trim()}”`, doing: "asking to send a message to another project", cat: "other" };
  if (tool === "send_message" && !input?.to && input?.reply_to) return { done: `Answered message ${input.reply_to}`, doing: "answering a message", cat: "other" };
  if (tool === "send_message") return { done: `Sent a message to item ${input?.to ?? "?"}${input?.needs_reply ? ", asking for an answer" : ""}`, doing: "sending a message", cat: "other" };
  if (tool === "run_check" && input?.quick === true) return { done: "Ran the project's quick check", doing: "running the project's quick check", cat: "run" };
  const words = Object.hasOwn(WORDS, tool) ? WORDS[tool] : null;
  const named = Object.hasOwn(NAMED, tool) ? NAMED[tool] : null;
  const given = named && typeof input?.[named[0]] === "string" ? input[named[0]].trim() : "";
  if (named && given) {
    // A file by its own name: its folder may be a path of the sandbox's, which says nothing to a person.
    const shown = tool === "read_web_page" ? given : given.split("/").pop() || given;
    return { done: `${named[1]} ${shown}`, doing: `${named[2]} ${shown}`, cat: CATS[tool] ?? "other", same: given };
  }
  return words && { done: words[0], doing: words[1], cat: CATS[tool] ?? "other" };
}

/** What one of Workroom's own tools gave an agent, as the person reads it: text of a file or of the web comes to the agent
 *  between two marked lines, with words around them that tell it whose text that is (`marked` in src/web/mod.rs). The
 *  person sees the text alone. The mark is new for each call, so a file that holds such a line itself hides nothing. */
export function withoutMarks(text: string): string {
  const start = /^----- text from (the web|the file) (\S+) -----\n/m.exec(text);
  if (!start) return text;
  const rest = text.slice(start.index + start[0].length);
  const end = rest.lastIndexOf(`\n----- end of the text from ${start[1]} ${start[2]} -----`);
  return end < 0 ? rest : rest.slice(0, end);
}
