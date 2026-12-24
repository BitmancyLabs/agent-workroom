// What Workroom calls the person, said or changed at any time. It is kept with them, not in the settings file (lib/me.ts).
import { ASK_NAME, sayName, useMe } from "../../lib/me";
import { TextControl, type useSaver } from "./controls";

const HELP = "Your name, as you want to see it. What you do still shows as “You”. Leave it empty to give no name.";
export const NAME_WORDS = [ASK_NAME, HELP];

const KEY = "me:name";

export function NameRow({ marks, save }: ReturnType<typeof useSaver>) {
  const me = useMe();
  if (!me) return null;
  const error = marks.errors[KEY];
  return (
    <div className="setting" id="settings-name">
      <div className="setting-text">
        <div className="setting-label">{ASK_NAME}{marks.saved[KEY] ? <span className="saved">✓ Saved</span> : null}</div>
        <div className="setting-help">{HELP}</div>
        {error ? <div className="setting-error" role="alert">{error}</div> : null}
      </div>
      <div className="setting-control">
        <TextControl key={me.name} own={me.name || null} inherited="Your name" label={ASK_NAME} fid={KEY} words save={(name) => void save(KEY, () => sayName(name ?? ""))} />
      </div>
    </div>
  );
}
