// seconds: 45
// What's new: a window that lists the changes a person notices, by version or day, newest first, with where things they
// knew moved to and a way to open each. It has a list that goes to a version and marks where you are, a filter by kind,
// and marks on what is new since the last look. It opens from the ··· menu beside Settings, and after an update from the one notification
// behind the bell that tells what is new; opening it marks that notification read. A new install is told nothing.
// Four window sizes, light and dark, with days and with made-up versions: readable, inside the screen.
//   node pages-whatsnew.mjs WORKROOM [PICTURE-FOLDER]
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { startWorkroom, sleep } from "./kitpage.mjs";

// Each entry is a file whose name is its id, at the top or in its version's folder; newest first is by the date and
// time each says, then by id.
const FOLDER = path.join(import.meta.dirname, "..", "src", "news");
const when = (e) => `${e.date} ${e.time} ${e.id}`;
const NEWS = fs.readdirSync(FOLDER, { recursive: true }).filter((f) => f.endsWith(".json") && path.basename(f) !== "release.json")
  .map((f) => ({ id: path.basename(f, ".json"), ...JSON.parse(fs.readFileSync(path.join(FOLDER, f), "utf8")) }))
  .sort((a, z) => (when(a) < when(z) ? 1 : -1));
const w = await startWorkroom("pages-whatsnew");
const { b, ok, get, post } = w;
const BOX = "#whats-new";
const SHEET = "[data-slot=sidebar][data-mobile=true]";
const notices = () => get("/api/notices");
const newsNotices = async () => (await notices()).notices.filter((n) => n.kind === "news");
async function openFromMenu(phone) {
  if (phone) { await b.click("#tab-more"); await b.wait(`${SHEET} #corner-more`, 5000); await b.click(`${SHEET} #corner-more`); }
  else await b.click("#corner-more");
  await b.wait("#news-open", 5000);
  await b.click("#news-open");
  await b.wait(`${BOX} [data-news]`, 10000);
  await b.settle();
}

// What the parts of the window that match `css` say: their words, or one of their data.
const seen = (css, data) => b.evaluate(`[...document.querySelectorAll('${BOX} ${css}')].map((e) => ${data ? `e.dataset.${data}` : "e.innerText.trim()"})`);
// The page's calls of GET /api/news answered by `news` (an expression; undefined for the server's own), and counted;
// what a setting saves waits while window.__hold is there.
const answer = (news) => b.onLoad(`(() => {
  const real = window.fetch.bind(window); window.__reads = 0;
  window.fetch = async (u, o) => {
    if (String(u).endsWith('/api/settings') && o?.method === 'POST' && window.__hold) await window.__hold;
    if (!String(u).includes('/api/news')) return real(u, o);
    window.__reads++;
    const said = await (${news});
    return said === undefined ? real(u, o) : new Response(JSON.stringify(said.body), { status: said.status ?? 200, headers: { 'content-type': 'application/json' } });
  };
})()`);

try {
  // The days below are worked out from the stored (UTC) dates, so they hold only on UTC.
  await b.timezone("UTC");
  await w.open("overview");
  await b.wait("#bell", 15000);
  ok((await newsNotices()).length === 0, "a new install is told nothing as news");

  // From the menu beside Settings.
  await openFromMenu(false);
  const DAYS = [...new Set(NEWS.filter((e) => !e.version).map((e) => e.date))];
  if (NEWS.every((e) => !e.version)) ok((await seen("[data-news-group]", "newsGroup")).join() === DAYS.map((d) => `next-${d}`).join(), "with no version yet the ··· menu opens What's new by day, newest first", (await seen("[data-news-group]", "newsGroup")).join());
  ok(!(await seen("[data-news-unseen]")).length, "on a new install nothing is marked as new");
  const big = Math.max(...DAYS.map((d) => NEWS.filter((e) => e.date === d && !e.version).length));
  ok(big < 12 || (await seen("[data-news]", "news")).length < NEWS.length, "a day with many changes shows the first few");
  while (await b.evaluate(`!!document.querySelector('${BOX} [data-news-more]')`)) await b.click(`${BOX} [data-news-more]`);
  const listed = await seen("[data-news]", "news");
  ok(JSON.stringify([...listed].sort()) === JSON.stringify(NEWS.map((e) => e.id).sort()), "and all of them once Show more is pressed: every entry is there once", JSON.stringify(listed));
  // The words of an entry, opened when it is one line.
  const words = async (id) => {
    if (await b.evaluate(`!!document.querySelector('${BOX} [data-news="${id}"] button[aria-expanded=false]')`)) await b.click(`${BOX} [data-news="${id}"] button[aria-expanded]`);
    return b.text(`${BOX} [data-news="${id}"]`);
  };
  const first = await words(NEWS[0].id);
  ok(first.includes(NEWS[0].title) && first.includes(NEWS[0].body), "an entry has its title and its words", first);
  const moved = NEWS.find((e) => e.moved.length);
  await words(moved.id);
  const movedText = await b.text(`${BOX} [data-news="${moved.id}"] [data-moved]`);
  ok(/Where things moved/i.test(movedText) && moved.moved.every((m) => movedText.includes(m.was) && movedText.includes(m.now)),
    "an entry that moved things says where each went", movedText);
  const opens = NEWS.find((e) => e.open), stays = NEWS.find((e) => !e.open);
  await words(stays.id);
  ok(!(await b.evaluate(`!!document.querySelector('${BOX} [data-news="${stays.id}"] [data-news-open]')`)), "an entry with no place to see it has no Open it");
  await words(opens.id);
  await b.click(`${BOX} [data-news="${opens.id}"] [data-news-open]`);
  await b.until(`location.hash.startsWith('#${opens.open}') && !document.querySelector('${BOX}')`, "the place", 10000).catch(() => {});
  ok((await b.evaluate("location.hash")).startsWith(`#${opens.open}`) && !(await b.evaluate(`!!document.querySelector('${BOX}')`)),
    "Open it goes to the place and the window closes", await b.evaluate("location.hash"));

  // An update: the Workroom has been used, then starts with two entries it has not told.
  await post("/api/chats", { prompt: "say hello" });
  await w.restart((home) => execFileSync("python3", ["-c",
    "import sqlite3,sys; c=sqlite3.connect(sys.argv[1]); c.executemany('DELETE FROM news_told WHERE id=?', [(i,) for i in sys.argv[2:]]); c.commit()",
    path.join(home, "workroom.db"), NEWS[0].id, NEWS[1].id]));
  const told = await newsNotices();
  ok(told.length === 1 && told[0].title === "What's new: 2 changes since you last looked" && told[0].read === false,
    "after an update, one notification tells what is new since the last start", JSON.stringify(told));
  await b.reload();
  await b.wait("#bell", 15000);
  await b.click("#bell");
  await b.wait("#notices [data-kind=news]", 10000);
  ok(/2 changes since you last looked/.test(await b.text("#notices [data-kind=news]")), "the bell lists it", await b.text("#notices [data-kind=news]"));
  const hash = await b.evaluate("location.hash");
  await b.click("#notices [data-kind=news] button");
  await b.wait(`${BOX} [data-news]`, 10000);
  await b.until("!document.querySelector('#notices')", "the list to close", 5000).catch(() => {});
  ok((await b.evaluate("location.hash")) === hash && !(await b.evaluate("!!document.querySelector('#notices')")),
    "the notification opens the What's new window where you are, and the list closes");
  let read = false;
  for (let i = 0; i < 50 && !read; i++) { read = (await newsNotices())[0]?.read === true; if (!read) await sleep(200); }
  ok(read, "and counts as read");
  // The marks: on what the notification told of, kept while the window is open, also when a setting saved meanwhile has
  // everything on the page read again (the server then says the two are seen).
  const groupOf = (e) => e.version || `next-${e.date}`;
  const marked = [...new Set([NEWS[0], NEWS[1]].map(groupOf))].join();
  const marks = () => b.evaluate(`[...document.querySelectorAll('${BOX} [data-news-unseen]')].map((e) => e.closest('[data-news-group]').dataset.newsGroup).join()`);
  const dots = () => b.evaluate(`[...document.querySelectorAll('${BOX} [data-news-jump] [role=img]')].map((e) => e.parentElement.dataset.newsJump).join()`);
  ok((await marks()) === marked && (await dots()) === marked, "what is new since the last look is marked beside its day and in the list", `${await marks()} | ${await dots()}`);
  await b.key("Escape");
  await openFromMenu(false);
  await b.until(`!document.querySelector('${BOX} [data-news-unseen]')`, "the marks to be gone", 10000).catch(() => {});
  ok(!(await marks()) && !(await dots()), "opened again, nothing is marked");
  await b.key("Escape");

  // A tab that opened the window before an update reads the list again when it is opened again. The program before
  // the update is played by its answer: the list without its newest entry.
  const stopOld = await b.onLoad(`(() => {
    const real = window.fetch.bind(window); let first = true;
    window.fetch = async (u, o) => {
      const r = await real(u, o);
      if (!String(u).includes('/api/news') || !first) return r;
      first = false;
      const body = await r.json();
      return new Response(JSON.stringify({ ...body, entries: body.entries.slice(1) }), { status: 200, headers: { 'content-type': 'application/json' } });
    };
  })()`);
  await b.reload();
  await b.wait("#bell", 15000);
  await openFromMenu(false);
  ok(!(await b.evaluate(`!!document.querySelector('${BOX} [data-news="${NEWS[0].id}"]')`)), "(the window first shows the list as the program before the update had it)");
  await b.key("Escape");
  await openFromMenu(false);
  await b.until(`!!document.querySelector('${BOX} [data-news="${NEWS[0].id}"]')`, "the new entry", 10000).catch(() => {});
  ok(await b.evaluate(`!!document.querySelector('${BOX} [data-news="${NEWS[0].id}"]')`), "opened again, the window reads the list again and shows the newest entry");
  await b.key("Escape");
  await stopOld();

  // The list read again while the window is open: a setting whose save ends then has all of the page read again.
  const now = (list) => JSON.stringify(NEWS.map((e) => ({ highlight: false, version: "", ...e, unseen: list.includes(e.id) })));
  const stopHeld = await answer(`{ body: { entries: window.__reads > 1 ? ${now([])} : ${now([NEWS[0].id])}, versions: [] } }`);
  await b.reload();
  await b.wait("#bell", 15000);
  await b.click("#settings-open"); await b.wait("#settings:not([hidden]) .setting", 10000);
  await b.evaluate("void (window.__hold = new Promise((r) => { window.__let = r; }))");
  await b.click(`#settings-body [data-key="rules.commands"] button[data-value]:not(.on)`);
  await openFromMenu(false);
  const before = await marks();
  await b.evaluate("window.__let()");
  await b.until("window.__reads > 1", "the list to be read again", 10000);
  await b.settle();
  ok(before === groupOf(NEWS[0]) && (await marks()) === before && (await dots()) === before, "the marks stay when the list is read again while the window is open", `${before} | ${await marks()}`);
  await b.key("Escape");
  await stopHeld();

  // While it loads, and when it fails: Try again reads it.
  const stopFail = await answer(`(window.__reads === 1 ? new Promise((r) => { window.__go = r; }) : Promise.resolve()).then(() => (window.__reads <= 2 ? { status: 500, body: { error: 'the list is away' } } : undefined))`);
  await b.reload();
  await b.wait("#bell", 15000);
  await b.click("#corner-more"); await b.wait("#news-open", 5000);
  await b.evaluate("document.querySelector('#news-open').click()");
  await b.wait(`${BOX} [aria-busy=true]`, 5000);
  ok(/Reading what is new/.test(await b.evaluate(`document.querySelector('${BOX} [role=status]').textContent`)), "the window says that it is reading the list");
  await b.evaluate("window.__go()");
  await b.wait(`${BOX} [role=alert]`, 15000);
  ok(/didn’t load/.test(await b.text(`${BOX} [role=alert]`)) && /the list is away/.test(await b.text(`${BOX} [role=alert]`)), "and says when it could not, and why", await b.text(`${BOX} [role=alert]`));
  await b.click(`${BOX} [role=alert] button`);
  await b.wait(`${BOX} [data-news]`, 10000);
  ok(true, "Try again reads it");
  await b.key("Escape");
  await stopFail();

  // ------------------------------------------------------------------------------ versions, made up
  const entry = (id, date, version, kind, more = {}) => ({ id, date, time: "10:00", version, kind, highlight: false, unseen: false, title: `Change ${id}`, body: `The words of ${id}, in a sentence long enough to take more than one line of a narrow window.`, open: "", moved: [], ...more });
  const many = ["fixed", "new", "improved"].flatMap((k) => [1, 2, 3, 4].map((n) => entry(`${k}${n}`, "2026-12-27", "0.0.9", k)));
  const MADE = { versions: [["0.0.10", "2026-12-29"], ["0.0.9", "2026-12-27"], ["0.0.8", "2026-11-30"]].map(([version, date]) => ({ version, date, time: "12:00" })),
    entries: [
      entry("waits", "2026-12-30", "", "fixed"),
      entry("small", "2026-12-29", "0.0.10", "fixed"), entry("tool", "2026-12-29", "0.0.10", "new", { unseen: true, open: "accounts" }),
      entry("star", "2026-12-28", "0.0.10", "improved", { highlight: true, moved: [{ was: "The old place", now: "The new place" }] }), entry("better", "2026-12-28", "0.0.10", "improved"),
      ...many, entry("only", "2026-11-29", "0.0.8", "improved"),
      entry("old1", "2026-11-20", "", "new", { highlight: true }), entry("old2", "2026-11-19", "", "fixed"),
    ] };
  const stopMade = await answer(`{ body: ${JSON.stringify(MADE)} }`);
  await b.viewport(1440, 900, false);
  await b.reload();
  await b.wait("#bell", 15000);
  await openFromMenu(false);
  const jumps = () => seen("[data-news-jump]", "newsJump");
  ok((await jumps()).join(" ") === "next-2026-12-30 0.0.10 0.0.9 0.0.8 before-2026-11-20 before-2026-11-19", "the list has the day in no version yet, the versions by number, and the days before versions", (await jumps()).join(" "));
  ok((await seen("nav [role=group] > span")).join() === "December 2026,November 2026,Before versions", "under their months, and Before versions", (await seen("nav [role=group] > span")).join());
  const head = (await b.text(`${BOX} [data-news-group="0.0.10"] h3`)) + " | " + (await b.text(`${BOX} [data-news-group="0.0.10"] [data-news-count]`));
  ok(/^Version 0\.0\.10 \| .*2026 · 4 changes$/.test(head), "a version says its name, its date and how many changes it has", head);
  const group = (v, css, data) => seen(`[data-news-group="${v}"] ${css}`, data);
  ok((await group("0.0.10", "[data-news]", "news")).join() === "star,tool,better,small", "the highlight comes first, then the others as Feature, Improved, Fixed", (await group("0.0.10", "[data-news]", "news")).join());
  ok((await group("0.0.10", "[data-news-kind]")).join() === "Improved,Feature,Improved,Fixed", "each change has its label", (await group("0.0.10", "[data-news-kind]")).join());
  ok((await group("0.0.9", "[data-news-kind]")).join() === "Feature,Improved,Fixed", "which shows once for changes of one kind in a row", (await group("0.0.9", "[data-news-kind]")).join());
  ok((await group("0.0.10", "p")).filter((t) => /^The words/.test(t)).length === 1 && /The words of star/.test((await group("0.0.10", "[data-news=star]"))[0]), "only the highlight shows its words");
  ok((await group("0.0.8", "[data-news=only] p")).length === 1, "a version with no highlight shows its first change in full");
  await b.click(`${BOX} [data-news=better] button`);
  ok(/The words of better/.test(await b.text(`${BOX} [data-news=better]`)) && await b.evaluate(`document.querySelector('${BOX} [data-news=better] button').getAttribute('aria-expanded') === 'true'`), "a change in one line opens to show its words");
  await b.click(`${BOX} [data-news=better] button`);
  ok(!/The words of better/.test(await b.text(`${BOX} [data-news=better]`)), "and closes");
  ok((await group("0.0.9", "[data-news]", "news")).length === 7 && (await group("0.0.9", "[data-news-more]"))[0] === "Show 5 more", "a version with many shows the first few and how many more there are", (await group("0.0.9", "[data-news-more]")).join());
  await b.click(`${BOX} [data-news-group="0.0.9"] [data-news-more]`);
  ok((await group("0.0.9", "[data-news]", "news")).join() === "new1,new2,new3,new4,improved1,improved2,improved3,improved4,fixed1,fixed2,fixed3,fixed4" && await b.evaluate(`document.activeElement.closest('[data-news]')?.dataset.news === 'new4'`),
    "the button shows the rest, and the focus goes to the first of them", await b.evaluate("document.activeElement.outerHTML.slice(0, 200)"));
  // The list goes to a version, and marks where you are.
  const here = () => b.evaluate(`document.querySelector('${BOX} [data-news-jump][aria-current]')?.dataset.newsJump`);
  // The mark follows the scroll a frame or two later.
  const hereIs = (v) => b.until(`document.querySelector('${BOX} [data-news-jump][aria-current]')?.dataset.newsJump === '${v}'`, `${v} to be marked`, 5000).then(() => true, () => false);
  const top = (v) => b.evaluate(`(() => { const s = document.querySelector('${BOX} [data-news-group="${v}"]'), n = s.parentElement; return Math.round(s.getBoundingClientRect().top - n.getBoundingClientRect().top); })()`);
  const scroll = async (to) => { await b.evaluate(`document.querySelector('${BOX} [role=region]').scrollTop = ${to}`); await b.settle(); };
  await scroll(0);
  ok(await hereIs("next-2026-12-30"), "at the top the first is marked", await here());
  await b.click(`${BOX} [data-news-jump="0.0.9"]`);
  ok(Math.abs(await top("0.0.9")) <= 1 && (await here()) === "0.0.9" && await b.evaluate("document.activeElement.innerText === 'Version 0.0.9'"), "pressing a version goes to it, for the keyboard and a screen reader too", `${await top("0.0.9")} ${await here()}`);
  await b.click(`${BOX} [data-news-jump="before-2026-11-20"]`);
  ok((await here()) === "before-2026-11-20", "one too near the end to come to the top is marked when pressed", await here());
  await scroll(`document.querySelector('${BOX} [data-news-group="0.0.10"]').offsetTop + 5`);
  ok(await hereIs("0.0.10"), "scrolling marks the version you are at", await here());
  await scroll(1e6);
  ok(await hereIs("before-2026-11-19"), "and the last one at the end", await here());
  // One kind.
  await b.click(`${BOX} [data-news-filter=fixed]`);
  ok((await jumps()).join(" ") === "next-2026-12-30 0.0.10 0.0.9 before-2026-11-19" && (await seen("[data-news-kind]")).every((t) => t === "Fixed") && (await group("0.0.10", "[data-news-count]"))[0].endsWith("· 1 fix"),
    "Fixed shows only what was fixed, and leaves out the versions and days with none of it", `${(await jumps()).join(" ")} | ${(await group("0.0.10", "[data-news-count]"))[0]}`);
  ok(!(await marks()) && await b.evaluate(`document.querySelector('${BOX} [data-news-filter=fixed]').getAttribute('aria-pressed') === 'true'`), "a version whose fixes were seen is not marked as new");
  await b.click(`${BOX} [data-news-filter=new]`);
  ok((await jumps()).join(" ") === "0.0.10 0.0.9 before-2026-11-20" && (await marks()) === "0.0.10", "Features shows the features, marked where one is new", `${(await jumps()).join(" ")} | ${await marks()}`);
  await b.click(`${BOX} [data-news-filter=all]`);
  ok((await jumps()).length === 6, "All shows everything again");
  // By keyboard: from the filters into the list, a jump with Enter, and on from there to that version's first line.
  await b.evaluate(`document.querySelector('${BOX} [data-news-filter=fixed]').focus()`);
  await b.key("Tab"); await b.key("Tab");
  ok(await b.evaluate("document.activeElement.dataset.newsJump === '0.0.10'"), "Tab goes from the filters through the list", await b.evaluate("document.activeElement.outerHTML.slice(0, 200)"));
  await b.key("Enter"); await b.key("Tab");
  ok(await b.evaluate("document.activeElement.closest('[data-news]')?.dataset.news === 'tool'"), "Enter goes to the version, and Tab on to its first change that opens", await b.evaluate("document.activeElement.outerHTML.slice(0, 200)"));
  await b.key("Enter");
  ok(/The words of tool/.test(await b.text(`${BOX} [data-news=tool]`)), "which Enter opens");
  await b.media([{ name: "prefers-reduced-motion", value: "reduce" }]);
  ok(await b.evaluate(`[...document.querySelectorAll('${BOX}, ${BOX} *')].every((e) => { const s = getComputedStyle(e); return s.animationName === 'none' && s.scrollBehavior === 'auto'; })`), "with less motion asked for, nothing in the window moves by itself");
  await b.media();
  await b.key("Escape");
  await stopMade();

  // ------------------------------------------------------------------------------ four sizes, light and dark
  for (const [what, made] of [["days", null], ["versions", MADE]]) {
    const stop = made && await answer(`{ body: ${JSON.stringify(made)} }`);
    for (const [wd, ht] of [[1440, 900], [950, 865], [710, 865], [390, 844]]) {
      for (const theme of ["light", "dark"]) {
        const size = `${what} ${wd} ${theme}`, phone = wd === 390;
        await b.viewport(wd, ht, phone);
        await b.evaluate(`localStorage.setItem('workroom.theme', '${theme}')`);
        await b.goto(`${w.url}#overview`);
        await b.reload();
        await b.settle();
        await openFromMenu(phone);
        ok(await b.evaluate("document.documentElement.classList.contains('dark')") === (theme === "dark"), `${size}: the page is in the ${theme} look`);
        const ratio = await w.contrast(`${BOX} [data-news] h4`), labels = [];
        for (const k of ["new", "improved", "fixed"]) labels.push(await w.contrast(`${BOX} [data-news-kind=${k}]`));
        ok(ratio >= 7 && labels.every((r) => r >= 4.5), `${size}: a title and the labels read against what is behind them`, `${ratio} ${labels}`);
        const box = await b.evaluate(`(() => { const r = document.querySelector('${BOX}').getBoundingClientRect(); return [r.left, r.right, r.top, r.bottom, innerWidth, innerHeight]; })()`);
        ok(box[0] >= -1 && box[1] <= box[4] + 1 && box[2] >= -1 && box[3] <= box[5] + 1, `${size}: the window is inside the screen`, JSON.stringify(box));
        ok(await b.evaluate(`(() => { const n = document.querySelector('${BOX} [role=region]'); return n.scrollWidth <= n.clientWidth && document.querySelector('${BOX}').scrollWidth <= document.querySelector('${BOX}').clientWidth; })()`), `${size}: nothing in it is pushed out sideways`);
        const beside = await b.evaluate(`(() => { const n = document.querySelector('${BOX} nav').getBoundingClientRect(), r = document.querySelector('${BOX} [role=region]').getBoundingClientRect(); return n.right <= r.left + 1 ? 'beside' : n.bottom <= r.top + 1 ? 'above' : 'over'; })()`);
        ok(beside === (wd >= 768 ? "beside" : "above"), `${size}: the list is ${wd >= 768 ? "beside" : "a row above"} the notes`, beside);
        if (phone) {
          const small = await b.evaluate(`(() => { const all = (css) => [...document.querySelectorAll('${BOX} ' + css)].map((e) => e.getBoundingClientRect().height);
            const lines = all('[data-news] button[aria-expanded]'), kinds = all('[data-news-filter]'); return { lines: lines.length, kinds: kinds.length, least: Math.min(...lines, ...kinds) }; })()`);
          ok(small.lines > 0 && small.kinds === 4 && small.least >= 44, `${size}: the one-line changes and the filter buttons are at least 44 px tall, to tap`, JSON.stringify(small));
        }
        await w.shot?.(`whatsnew-${what}-${wd}-${theme}.png`);
        const lastKey = (await seen("[data-news-jump]", "newsJump")).at(-1);
        await b.click(`${BOX} [data-news-jump="${lastKey}"]`);
        const last = await b.evaluate(`(() => { const inside = (e, p) => { const r = e.getBoundingClientRect(), q = p.getBoundingClientRect(); return r.top >= q.top - 1 && r.bottom <= q.bottom + 1 && r.left >= q.left - 1 && r.right <= q.right + 1; };
          return inside(document.querySelector('${BOX} [data-news-group="${lastKey}"] h3'), document.querySelector('${BOX} [role=region]')) && inside(document.querySelector('${BOX} [data-news-jump="${lastKey}"]'), document.querySelector('${BOX} nav')); })()`);
        ok(last, `${size}: pressing the oldest shows its notes, and it in the list`);
        await b.key("Escape");
      }
    }
    await stop?.();
  }

  // ------------------------------------------------------------------------------ the day where the browser is
  // Each entry says its date and time in UTC; the page turns it into the day it was where the browser is.
  await b.viewport(1440, 900, false);
  await b.timezone("America/Chicago");
  const stopLocal = await answer(`{ body: ${JSON.stringify({ versions: [], entries: [
    entry("late-night", "2026-12-29", "", "fixed", { time: "01:57" }),
    entry("afternoon", "2026-12-29", "", "new", { time: "15:00" }),
  ] })} }`);
  await b.reload();
  await b.wait("#bell", 15000);
  await openFromMenu(false);
  ok((await seen("[data-news-group]", "newsGroup")).join() === "next-2026-12-28,next-2026-12-29",
    "in Chicago the entry of 01:57 UTC stands under the day before, and the later one under the day it was written", (await seen("[data-news-group]", "newsGroup")).join());
  const heading = await b.text(`${BOX} [data-news-group="next-2026-12-28"] h3`);
  ok(/December 28/.test(heading), "and its heading names the day it was there", heading);
  await b.key("Escape");
  await stopLocal();
} catch (e) { await w.done(e); }
await w.done();
