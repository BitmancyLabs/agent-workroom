// What the Settings window and a project's settings window share, besides the rows (controls.tsx).
import { loadConsent } from "../../lib/consent";
import { loadState } from "../../lib/appState";
import { hide } from "../../lib/overlay";

// A saved change lets agents do more than "Before you start" said when it was accepted: no agent starts until it is
// read again. A change that only lets them do less needs nothing.
export const closeSettings = () => { hide("settings"); hide("project-settings"); };
// The settings file was changed by hand into something Workroom cannot use.
export const Unusable = ({ problem }: { problem?: string | null }) =>
  problem ? <div className="banner bad" role="alert">{problem}</div> : null;

// After a save: the page's picture of what agents run with, and whether "Before you start" holds, as the server has them now.
export function afterSave() {
  void loadState().catch(() => {});
  void loadConsent(false).catch(() => {});
}
