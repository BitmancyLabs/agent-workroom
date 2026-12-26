// Where a person sees and stops what they always allow between two projects, from a message that went by it.
import { openProjectSettings } from "../lib/openSettings";

export function AlwaysWhere({ project }: { project: number }) {
  return <button type="button" className="link always-where" onClick={() => void openProjectSettings(project, "directions")}>See or stop what is always allowed</button>;
}
