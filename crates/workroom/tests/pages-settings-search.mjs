// seconds: 16
// The search in Settings and in a project's settings, as a person who does not know which section holds a setting uses
// it: a few words show the matching rows of every section, a row found can be changed there, words that match nothing
// say so with a way back, and Escape takes the words out before it closes the window. The same at every window size.
//   node pages-settings-search.mjs WORKROOM [PICTURE-FOLDER]
import { startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-settings-search");
const { b, ok, get } = w;
const pid = w.project.id;
const shown = (root, css) => b.evaluate(`[...document.querySelectorAll('${root} ${css}')].filter((e) => e.checkVisibility()).map((e) => e.dataset.key ?? e.dataset.section)`);
const type = async (css, words) => { await b.evaluate(`document.querySelector('${css}').select()`); await b.type(css, words); await b.settle(); };
const value = (css) => b.evaluate(`document.querySelector('${css}').value`);
const inside = (css) => b.evaluate(`(() => { const e = document.querySelector('${css}'), r = e.getBoundingClientRect(), p = e.closest('.panel'), q = p.getBoundingClientRect(); return r.width > 120 && r.left >= q.left && r.right <= q.right + 1 && p.scrollWidth <= p.clientWidth + 1; })()`);

try {
  for (const [width, height, phone] of [[1280, 900], [950, 865], [710, 860], [390, 844, true]]) {
    const at = `${width} wide`;
    await b.viewport(width, height, !!phone);
    await w.open("tasks");
    // On a phone Settings is behind More, as every page's menu is.
    if (phone) { await b.click("#tab-more"); await b.wait("[data-slot=sidebar][data-mobile=true] #settings-open", 5000); }
    await b.click("#settings-open"); await b.wait("#settings:not([hidden]) .setting", 10000); await b.settle();
    ok(await inside("#settings-find"), `${at}: the search box is in the window, whole`);
    const before = await shown("#settings-body", ".settings-sec");
    ok(before.length === 1, `${at}: without words, one section shows`, before);

    // Words of a label, in any order, find a row wherever it is, under its section's name.
    await type("#settings-find", "notif browser");
    const one = await shown("#settings-body", ".setting");
    ok(one.length === 1 && one[0] === "browser.notify" && (await shown("#settings-body", ".settings-sec")).join() === "general" && /1 found/.test(await b.text("#settings-find-found")),
      `${at}: a few words find one setting in the section that holds it, and say how many were found`, one);
    await type("#settings-find", "command");
    const many = await shown("#settings-body", ".setting"), secs = await shown("#settings-body", ".settings-sec");
    ok(many.includes("rules.commands") && many.includes("rules.read_commands") && !many.includes("rules.edits") && secs.length >= 1, `${at}: a word finds every setting it is in, and no other`, many);
    if (width === 950) await w.shot("settings-search-950.png");
    if (phone) await w.shot("settings-search-phone.png");

    // A row found is changed where it shows, and stays.
    const want = width === 950 ? "allow" : "ask";
    await b.click(`#settings-body [data-key="rules.commands"] [data-value=${want}]`);
    await waitFor(async () => (await get("/api/settings")).settings.find((r) => r.key === "rules.commands").file_value === want, "the rule to be saved", 10000);
    await b.settle();
    ok((await shown("#settings-body", ".setting")).includes("rules.commands") && await value("#settings-find") === "command", `${at}: a setting found is changed there, and the search stays`);

    await type("#settings-find", "network");
    ok((await shown("#settings-body", ".setting")).includes("agent.egress"), `${at}: a section's name finds what is in it`, await shown("#settings-body", ".setting"));

    await type("#settings-find", "zzz nothing");
    ok((await shown("#settings-body", ".setting")).length === 0 && /No setting matches “zzz nothing”/.test(await b.text("#settings-none")), `${at}: words that match nothing say so`);
    await b.click("#settings-none button");
    ok(await value("#settings-find") === "" && (await shown("#settings-body", ".settings-sec")).join() === before.join(), `${at}: Clear the search goes back to the section that was open`);

    // Escape takes the words out first, then closes the window; a section picked on the left ends the search too.
    await type("#settings-find", "command");
    await b.key("Escape"); await b.settle();
    ok(await value("#settings-find") === "" && !(await b.evaluate("document.querySelector('#settings').hidden")), `${at}: Escape takes the words out and leaves Settings open`);
    await type("#settings-find", "command");
    await b.click("#settings-nav [data-section=general]");
    ok(await value("#settings-find") === "" && (await shown("#settings-body", ".settings-sec")).join() === "general", `${at}: picking a section ends the search and shows that section`);
    await b.evaluate("document.querySelector('#settings-find').focus()");
    await b.key("Escape"); await b.settle();
    ok(await b.evaluate("document.querySelector('#settings').hidden"), `${at}: Escape with no words closes Settings`);

    // A project's settings: its parts and its rows alike, and what was typed in a part is kept through a search.
    await b.click(`#project-table tr[data-project="${pid}"] .project-settings-open`);
    await b.wait("#ps-find", 10000);
    ok(await inside("#ps-find"), `${at}: a project's settings have the search box, whole`);
    await b.type("#ps-setup-command", "make deps");
    await type("#ps-find", "deploy");
    ok((await shown("#ps-body", ".settings-sec")).join() === "after-finish" && /1 found/.test(await b.text("#ps-find-found")), `${at}: a project's part is found by what it is for ("deploy" finds After Finish)`, await shown("#ps-body", ".settings-sec"));
    await type("#ps-find", "changing files");
    ok((await shown("#ps-body", ".setting")).join() === "rules.edits", `${at}: and a setting by its words`, await shown("#ps-body", ".setting"));
    if (width === 950) await w.shot("project-settings-search-950.png");
    await type("#ps-find", "zzz");
    ok(/No setting matches “zzz”/.test(await b.text("#ps-none")), `${at}: nothing found is said there too`);
    await b.click("#ps-none button"); await b.settle();
    ok(await value("#ps-setup-command") === "make deps", `${at}: what was typed and not saved is still there after a search`);
    await b.click("#ps-close");
  }
} catch (e) { await w.done(e); }
await w.done();
