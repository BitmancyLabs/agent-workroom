// seconds: 6
// needs the network: this machine's own address on a private network stands for another computer there
// fits: crates/workroom/src/engine/model_server/* crates/workroom/web-app/src/pages/model-servers.tsx crates/workroom/web-app/src/pages/server-password.tsx crates/workroom/web-app/src/pages/account-dialog.tsx crates/workroom/web-app/src/lib/modelServer.ts crates/workroom/web-app/src/lib/accountForm.ts crates/workroom/web-app/src/lib/accountSave.ts
// A model server on another computer of a private network, with no https: the key waits for a yes, which is asked with what
// it means, and holds for that server alone.
//   node pages-server-unencrypted.mjs WORKROOM [PICTURE-FOLDER]
import os from "node:os";
import { startWorkroom, FITS } from "./kitpage.mjs";
import { serverForm, standIn } from "./server-form.mjs";

const WORD = `kk-${crypto.randomUUID()}`;
const FAR = Object.values(os.networkInterfaces()).flat().map((a) => a.address).find((a) => /^(10|192\.168|172\.(1[6-9]|2\d|3[01]))\./.test(a));
if (!FAR) {
  console.log("NOT CHECKED: this machine has no address on a private network");
  process.exit(process.env.CI ? 1 : 0);
}
const far = await standIn(["far-away"], { key: WORD, host: FAR }), next = await standIn(["next-door"], { key: WORD, host: FAR });

const w = await startWorkroom("pages-server-unencrypted", { env: { WORKROOM_TEST_MODEL_PORTS: String(next.address().port) } });
const { b, ok, get, press, noDialog } = w;
const { input, value, openForm, answered, find } = serverForm(w);

let error;
try {
  await openForm();
  const farAt = `${FAR}:${far.address().port}`;
  await b.type(input("password"), WORD);
  const asks = await find(farAt);
  ok(/yours was not sent: nothing is encrypted on the way/.test(asks) && /Others on the same network could read the key/.test(await b.text("#key-unencrypted")),
    "for a server with no https the key is held back, and the form asks with what it means", asks);
  await w.shot("address-unencrypted.png");
  await b.viewport(390, 844);
  ok(await b.evaluate(FITS), "that fits a phone"); await w.shot("address-unencrypted-phone.png");
  await b.viewport();
  await b.type(input("base_url"), "192.0.2.7:8000");
  ok(!(await b.evaluate("!!document.querySelector('#key-unencrypted')")), "it is not asked for another address");
  await find(farAt);
  await b.click("#key-unencrypted-yes");
  await b.until(`document.querySelector('${input("model")}').value !== ""`, "the model to be filled in");
  ok((await value("model")) === "far-away" && (await b.evaluate("document.querySelector('#key-unencrypted [role=switch]').getAttribute('aria-checked')")) === "true", "with the yes the models are read", await value("model") + await b.evaluate("document.querySelector('#key-unencrypted')?.outerHTML"));
  const yes = "#key-unencrypted [role=switch]";
  await b.click(yes);
  ok((await b.evaluate(`document.querySelector('${yes}').getAttribute('aria-checked')`)) === "false", "taken back, the question stays to be answered again");
  await b.click(yes); await b.wait(`${yes}[aria-checked=true]`); await answered();
  await b.click("#account-form-save");
  await b.until("/Account added/.test(document.querySelector('[data-slot=dialog-content]')?.innerText ?? '')", "the account to be added");
  const away = (await get("/api/accounts")).accounts.find((a) => a.model === "far-away");
  ok(away?.key_unencrypted === true && away.usage.ok === true, "and the account is saved with it", JSON.stringify(away?.usage));
  await press("Done"); await noDialog();
  // The same account on another server there, known by its address alone: a yes of its own, given once.
  await b.click(`#account-list li[data-account="${away.id}"] button[aria-label^='More for']`); await b.click(`#account-edit-${away.id}`); await b.wait("#account-form");
  await b.type(input("password"), WORD);
  await b.type(input("model"), "");
  await find(FAR);
  await b.click("#key-unencrypted-yes");
  await b.until(`document.querySelector('${input("model")}').value === "next-door"`, "the other server's model to be filled in");
  ok((await b.evaluate(`document.querySelector('${yes}').getAttribute('aria-checked')`)) === "true", "the yes for an address with no port holds for the server that was found there");
  await b.click("#account-form-save"); await b.until("!document.querySelector('#account-form')", "the account to be saved");
  const moved = (await get("/api/accounts")).accounts.find((a) => a.id === away.id);
  ok(moved.base_url === `http://${FAR}:${next.address().port}` && moved.key_unencrypted === true && moved.usage.ok === true, "and the account is saved with the new server and its own yes", JSON.stringify(moved.usage));
  if (await b.evaluate("!!document.querySelector('[data-slot=dialog-content]')")) await press("Done");
  await noDialog();
} catch (e) {
  error = e;
}
for (const s of [far, next]) { s.closeAllConnections?.(); s.close(); }
await w.done(error);
