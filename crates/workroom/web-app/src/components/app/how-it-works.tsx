// What Workroom promises, in three tiles, for somebody who meets it for the first time: setup's first screen and an
// Overview with no project yet both show these words.
const TILES: [string, string][] = [
  ["Agents work behind a wall", "Each task works on a copy of your project, behind a wall, and reaches only the places you allow."],
  ["You decide", "Requests, questions and finishing come to you. Your rules say what passes without asking."],
  ["Every step is recorded", "Everything an agent does is written down. You can check the record at any time: a line changed afterwards is noticed."],
];
export const HowItWorks = () => (
  <div className="tiles">{TILES.map(([title, words]) => <div className="tile" key={title}><b>{title}</b><span className="dim">{words}</span></div>)}</div>
);
