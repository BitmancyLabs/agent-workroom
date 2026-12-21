// Lightweight navigation metadata and launchers shared by the Shell and work views, kept separate from
// SettingsPage.tsx and ProjectSettingsPage.tsx so the full-page Settings views lazy-load in ui-settings.js.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { Bot, CheckSquare, Cpu, FileText, Globe, Pause, Server, Shield, SlidersHorizontal, Timer } from "lucide-react";
import type { SettingsPage as NavPage } from "@/components/workbench/settings-nav";
import { go, place } from "../lib/route";

export const GLOBAL_SETTINGS_NAV: NavPage[] = [
  { id: "general", label: "General", group: "Preferences", icon: SlidersHorizontal, keywords: ["theme", "dark", "light", "notifications", "remote", "branch", "git"] },
  { id: "rules", label: "Rules", group: "Safety", icon: Shield, keywords: ["allow", "ask", "deny", "edits", "commands", "read", "tools", "mode", "permissions"] },
  { id: "network", label: "Network", group: "Safety", icon: Globe, keywords: ["egress", "proxy", "internet", "sites", "domains", "allow-list"] },
  { id: "agent", label: "Agent", group: "Agents & Automation", icon: Bot, keywords: ["accounts", "default", "fallback", "messages", "sessions", "tools", "folders", "reference", "acp", "program", "login", "quiet", "warm"] },
  { id: "automation", label: "Automation", group: "Agents & Automation", icon: Timer, keywords: ["schedules", "webhooks", "intake", "cron", "triggers"] },
  { id: "advanced", label: "Server and files", group: "System", icon: Server, keywords: ["home", "host", "port", "https", "tls", "cert", "backup", "data", "config", "env", "environment", "projects"] },
];

export function openSettings(section?: string) {
  go(place("settings", section ? [section] : []));
}

// What each account a task on a project with no settings of its own can run reaches now.
const placesOf = (k: any) => ((k.network ?? []).length ? k.network.map((x: string) => x.replace(/:443$/, "")).join(", ") : "nothing");
export function reachLines(st: any): { word: string; text: string }[] {
  const kinds: any[] = st?.kinds ?? [];
  return kinds.map((k) => ({
    word: k.word,
    text: k.default ? `New work runs as ${k.name}, which reaches ${placesOf(k)}.` : `${k.name}, in a task you choose it for, reaches ${placesOf(k)}.`,
  }));
}

export type ProjectSection = "basics" | "new-tasks" | "context" | "coordinator" | "checks" | "permissions" | "pause";

export const PROJECT_SETTINGS_NAV: NavPage[] = [
  { id: "basics", label: "Basics", group: "Project", icon: SlidersHorizontal, keywords: ["name", "goal", "about", "organization", "org", "workflow", "schedule", "tag", "intake"] },
  { id: "new-tasks", label: "Defaults for new tasks", group: "Project", icon: Cpu, keywords: ["agent", "model", "thinking", "effort"] },
  { id: "context", label: "Agent context", group: "Project", icon: FileText, keywords: ["instructions", "memory", "notes", "prompt", "agents.md", "claude.md"] },
  { id: "coordinator", label: "Coordinator", group: "Project", icon: Bot, keywords: ["lead", "wakes", "propose", "tasks"] },
  { id: "checks", label: "Checks & Finish", group: "Execution", icon: CheckSquare, keywords: ["setup", "check", "test", "prepare", "carry", "manual", "fix", "retry", "sandbox", "nested", "ci", "github", "browser", "playwright", "after finish", "deploy", "unsandboxed"] },
  { id: "permissions", label: "Permissions & access", group: "Safety", icon: Shield, keywords: ["rules", "network", "egress", "tools", "reference", "shared", "folders", "always allowed", "grants", "acp", "override"] },
  { id: "pause", label: "Pause or archive", group: "Lifecycle", icon: Pause, keywords: ["stop", "resume", "unarchive", "archive", "disable"] },
];

export const SECTION_MAP: Record<string, ProjectSection> = {
  basics: "basics",
  "new-tasks": "new-tasks",
  context: "context",
  instructions: "context",
  coordinator: "coordinator",
  checks: "checks",
  check: "checks",
  setup: "checks",
  after: "checks",
  permissions: "permissions",
  shares: "permissions",
  pause: "pause",
};

export function openProjectSettings(id: number, section?: "basics" | "check" | "checks" | "setup" | "after" | "instructions" | "context" | "coordinator" | "shares" | "permissions" | "new-tasks" | "pause") {
  const target = section ? SECTION_MAP[section] : undefined;
  go(place("project", target ? [String(id), "settings", target] : [String(id), "settings"]));
}

// Default value parsed from the setting's description ("(default ask)", "(default: `claude` found on PATH)").
export function defaultOf(r: any): string | null {
  const m = /\(default:? ([^);]*)/.exec(r.what ?? "");
  return m ? m[1].split(": ")[0].trim() : null;
}
