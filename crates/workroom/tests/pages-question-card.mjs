// seconds: 20
// fits: crates/workroom/web-app/src/task/Asks.tsx crates/workroom/web-app/src/task/Details.tsx
// Several questions of an agent on one card are answered together: the card says how many there are and that they are sent
// together, and one left open says so where it stands, instead of the answers being refused in a note. And what a task's
// cost is stands under it in words, not behind a pointer.
//   node pages-question-card.mjs WORKROOM [PICTURE-FOLDER]
import { startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-question-card");
const { b, ok, get, post } = w;
const choice = (question, multiSelect, ...labels) => ({ question, header: "Choice", multiSelect, options: labels.map((label) => ({ label, description: label })) });

try {
  const questions = [choice("Which tone?", false, "Warm", "Playful"), choice("Which places?", true, "Email", "Shop window", "Leaflet"), choice("Which price?", false, "24 euro", "29 euro")];
  const { id } = await post("/api/tasks", { project_id: w.project.id, title: "Launch text", prompt: `call 0.17\naskuse AskUserQuestion ${JSON.stringify({ questions })}\nsay Done.` });
  await post(`/api/tasks/${id}/start`);
  await waitFor(async () => (await get(`/api/tasks/${id}`)).permissions.length, "the questions", 30000);
  await b.viewport(1280, 900); await b.goto(`${w.url}#task-${id}`); await b.wait("#asks .q-send", 20000); await b.settle();
  const said = await b.text("#asks .question");
  ok(/asks you 3 things\. Answer each, then send them together/.test(said) && /1 of 3/.test(said) && /2 of 3: pick all that fit/.test(said) && /3 of 3/.test(said), "the card says how many questions there are, and that they are sent together", said);

  await b.click("#asks .q-option[data-label='Warm']"); await b.click("#asks .q-option[data-label='Email']"); await b.click("#asks .q-option[data-label='Leaflet']");
  ok((await get(`/api/tasks/${id}`)).permissions.length === 1, "a pick alone sends nothing while there are more");
  await b.click("#asks .q-send"); await b.wait("#asks .q-open", 5000);
  const open = await b.evaluate("(() => { const all = [...document.querySelectorAll('#asks .q-open')]; return [all.length, all[0].parentElement.querySelector('.q-text').textContent.trim(), all[0].parentElement.contains(document.activeElement)]; })()");
  ok(open[0] === 1 && open[1] === "Which price?" && open[2], "sent too early, the one left open says so in its place, and the writing is there", JSON.stringify(open));
  await w.shot("question-open.png");
  await b.type("#asks .q-own[aria-invalid]", "27 euro"); await b.gone("#asks .q-open", 5000);
  await b.click("#asks .q-send");
  await waitFor(async () => !(await get(`/api/tasks/${id}`)).permissions.length, "the answers to be taken", 20000);
  const given = (await get(`/api/tasks/${id}`)).events.filter((e) => e.kind === "answer").pop();
  ok(/Warm/.test(JSON.stringify(given)) && /Email, Leaflet/.test(JSON.stringify(given)) && /27 euro/.test(JSON.stringify(given)), "all three answers go together", JSON.stringify(given));

  await b.until("document.querySelectorAll('#stream .asked li').length === 3", "all three questions in the conversation", 10000);
  await b.until("[...document.querySelectorAll('#stream .say')].some((e) => /1\\. Warm\\s+2\\. Email, Leaflet\\s+3\\. 27 euro/.test(e.innerText))", "the answers in the order asked", 10000);
  ok(true, "afterwards all questions stand in the conversation, and the answers in their order");

  await b.until("/\\$0\\.17/.test(document.querySelector('#d-cost')?.textContent ?? '')", "the cost", 20000);
  ok(/What the agent's program reported, not a bill\. With a plan, you pay the plan's price/.test(await b.text("#d-cost-why")), "under the cost stands what it is", await b.text("#d-facts"));
  await b.viewport(390, 844); await b.reload(); await b.wait(`#t-key[data-id="${id}"]`, 20000); await b.settle();
  ok(await b.evaluate("document.documentElement.scrollWidth <= innerWidth"), "nothing is wider than a phone");
} catch (e) { await w.done(e); }
await w.done();
