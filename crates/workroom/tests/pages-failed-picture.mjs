// seconds: 33
// fits: crates/workroom/tests/kitpage.mjs crates/workroom/tests/browser.mjs
// A check that fails leaves a picture of the page and a text file where WORKROOM_TEST_PICTURES names a folder, and changes
// nothing else. Each case is a process of its own whose checks fail on purpose, as a pages-*.mjs file would run.
//   node pages-failed-picture.mjs WORKROOM
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { browser } from "./browser.mjs";

if (!browser()) { console.log("pages-failed-picture: NOT RUN, there is no Chromium or Chrome on this machine"); process.exit(process.env.CI ? 1 : 0); }
const kit = path.join(import.meta.dirname, "kitpage.mjs");
const scratch = fs.mkdtempSync("/var/tmp/workroom-failed-picture-");
let checks = 0, bad = 0;
const ok = (c, what, detail = "") => { checks++; console.log(`${c ? "ok    " : "FAILED"} ${what} ${c ? "" : `[${detail}]`}`); if (!c) bad++; };
// Runs `walk` with `w` at hand and the variable set to `folder` (left out with none).
const run = (walk, folder, start = "startWorkroom") => {
  const env = { ...process.env };
  delete env.WORKROOM_TEST_PICTURES;
  if (folder) env.WORKROOM_TEST_PICTURES = folder;
  const r = spawnSync(process.execPath, ["--input-type=module", "-e",
    `const { ${start} } = await import(${JSON.stringify(kit)}); const w = await ${start}("made-up"); ${walk}`, "kit", process.argv[2]], { encoding: "utf8", timeout: 90000, env });
  // Its lines, without those a busy machine adds (a slow start).
  const lines = r.stdout.split("\n").filter((l) => /^(ok|FAILED|made-up:|note   (a|no) picture)/.test(l));
  return { code: r.status, lines, notes: lines.filter((l) => l.startsWith("note")), rest: lines.filter((l) => !l.startsWith("note")), all: r.stdout + r.stderr };
};
const files = (folder) => (fs.existsSync(folder) ? fs.readdirSync(folder).sort() : []);
const ONE = `w.ok(true, "it holds"); w.ok(false, "The page's list: has one (made up) row too many", "two"); await w.done();`;

try {
  const one = `${scratch}/one`, name = "made-up-02-The-page-s-list-has-one-made";
  const a = run(ONE, one);
  const png = fs.existsSync(`${one}/${name}.png`) ? fs.readFileSync(`${one}/${name}.png`) : Buffer.alloc(0);
  ok(a.code === 1 && a.notes.join() === `note   a picture of it: ${name}.png` && a.lines.indexOf(a.notes[0]) > a.lines.findIndex((l) => l.startsWith("FAILED")),
    "a failed check is followed by a line that names its picture, and the test ends with 1", a.all);
  ok(png.subarray(0, 8).toString("hex") === "89504e470d0a1a0a", "the picture is a PNG", files(one).join());
  const text = files(one).includes(`${name}.txt`) ? fs.readFileSync(`${one}/${name}.txt`, "utf8") : "";
  ok(text.startsWith("FAILED The page's list: has one (made up) row too many [two]\n") && /\naddress: http:\/\/127\.0\.0\.1:\d+\/.*\nwindow: \d+ x \d+\n/.test(text)
    && /\nerrors of the page:\nnone\n/.test(text) && /\nWorkroom \S+ is at http/.test(text), "the text file has the check, the address, the window, the errors and Workroom's last lines", text);

  const many = `${scratch}/many`;
  const six = run(`for (let i = 1; i < 6; i++) w.ok(false, "no " + i); await w.done(new Error("made up"));`, many);
  ok(six.code === 1 && six.rest.filter((l) => l.startsWith("FAILED")).length === 6 && six.notes.length === 5
    && files(many).join() === [1, 2, 3, 4, 5].flatMap((i) => [`made-up-0${i}-no-${i}.png`, `made-up-0${i}-no-${i}.txt`]).join(), "six failures leave the first five pictures", `${files(many)} ${six.all}`);
  const ended = `${scratch}/ended`;
  run(`await w.done(new Error("made up"));`, ended);
  ok(files(ended).join() === "made-up-01-the-walk-through-made-up-ran-to.png,made-up-01-the-walk-through-made-up-ran-to.txt", "an error that ends the walk leaves a picture", files(ended).join());

  // The second browser is 300 wide and on a page of its own, so its picture and its text can be told from the first's.
  const two = `${scratch}/two`;
  const both = run(`const { openBrowser } = await import(${JSON.stringify(path.join(import.meta.dirname, "browser.mjs"))});
    const second = await openBrowser(w.base + "/second"); await second.viewport(300, 200, false); second.errors.push("made up in the second");
    await w.b.text("body"); w.ok(false, "first"); w.ok(second.errors.length === 0, "second"); await second.close(); await w.done(new Error("made up"));`, two);
  const [inFirst, inSecond, after] = files(two).filter((f) => f.endsWith(".txt")).map((f) => fs.readFileSync(`${two}/${f}`, "utf8"));
  const wide = files(two).filter((f) => f.endsWith(".png")).map((f) => fs.readFileSync(`${two}/${f}`).readUInt32BE(16) === 300);
  ok(wide.join() === "false,true,false" && /\naddress: http/.test(inFirst) && /\nnone\n/.test(inFirst) && /\naddress: about:blank\nwindow: 300 x 200\n/.test(inSecond) && /\nmade up in the second\n/.test(inSecond),
    "with two browsers the picture and the text are of the one the test used last", `${wide} ${inFirst} ${inSecond} ${both.all}`);
  ok(/\nbrowser: number 1 of the 2 /.test(inFirst) && /\nbrowser: number 2 of the 2 .*closed by then: none\n/.test(inSecond) && /\nbrowser: number 1 of the 2 .*closed by then: number 2\n/.test(after),
    "and the text says which browser it is, and which was closed by then", `${inSecond} ${after}`);

  const alone = run(`w.ok(false, "no browser"); await w.stop(); w.end();`, `${scratch}/alone`, "bootWorkroom");
  ok(alone.code === 1 && alone.notes.length === 1 && files(`${scratch}/alone`).join() === "made-up-01-no-browser.txt", "a test that opens its browser another way, as phone.mjs does, leaves the text file alone", alone.all);

  fs.writeFileSync(`${scratch}/file`, "");
  const not = run(ONE, `${scratch}/file/below`);
  ok(not.code === 1 && not.notes.length === 1 && not.notes[0].startsWith(`note   no picture of ${name}: `) && not.rest.join() === a.rest.join(), "a folder that can't be written is one note, and changes nothing else", not.all);
  const before = files(scratch).join(), none = run(ONE);
  ok(none.code === 1 && none.notes.length === 0 && none.rest.join() === a.rest.join() && files(scratch).join() === before, "without the variable there is no note and no file", none.all);
} finally {
  fs.rmSync(scratch, { recursive: true, force: true });
}
console.log(`pages-failed-picture: ${checks - bad} of ${checks} checks held`);
process.exit(bad ? 1 : 0);
