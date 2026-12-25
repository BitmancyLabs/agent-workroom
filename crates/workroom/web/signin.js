// The sign-in page. With a page password set, the password goes to /api/signin and a right one brings the page
// itself. With none set yet, the one-time setup link (#setup=CODE, which the browser never sends to a server) lets
// this browser choose it at /api/setup.
"use strict";

// Light or dark as the system is, or as this browser chose on the page: the design system's colours follow the `dark`
// class on <html>.
{
  let choice = null;
  try { choice = localStorage.getItem("workroom.theme"); } catch { /* private mode */ }
  const system = matchMedia("(prefers-color-scheme: dark)");
  const apply = () => document.documentElement.classList.toggle("dark", choice === "dark" || (choice !== "light" && system.matches));
  if (choice === "light" || choice === "dark") document.documentElement.dataset.theme = choice;
  apply();
  system.addEventListener("change", apply);
}

const code = (location.hash.match(/^#setup=([0-9a-f]+)$/) || [])[1] || "";

// `then`: what is done with a good answer; else the page itself is loaded. `noAnswer`: what to say when none came.
async function post(path, body, error, button, then, noAnswer) {
  error.textContent = "";
  button.disabled = true;
  try {
    const r = await fetch(path, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify(body),
    });
    if (r.ok) {
      // The page offers Sign out in a browser that signed in here: its session cookie is out of the page's reach, and
      // this user's own browser on the machine never signs in. The mark is this browser's, for this address alone.
      try { localStorage.setItem("workroom.signed-in", "1"); } catch { /* private mode: no Sign out offered */ }
      if (then) return then(await r.json());
      // The code is used up: keep it out of the address bar and the history. Any other address is the place on the page
      // the person asked for, and stays.
      if (code) history.replaceState(null, "", "/");
      location.reload();
      return;
    }
    const answer = await r.json().catch(() => ({}));
    error.textContent = answer.error || `failed (${r.status})`;
  } catch (e) {
    error.textContent = noAnswer || `cannot reach Workroom: ${e.message}`;
  } finally {
    button.disabled = false;
  }
}

const signin = document.getElementById("signin");
signin.addEventListener("submit", (event) => {
  event.preventDefault();
  const typed = document.getElementById("password").value;
  post("/api/signin", { password: typed }, // leak-gate: allow form field name, no secret
    document.getElementById("error"), signin.querySelector("button"));
});

const setup = document.getElementById("setup");
setup.addEventListener("submit", (event) => {
  event.preventDefault();
  const error = document.getElementById("setup-error");
  const password = document.getElementById("new-password").value; // leak-gate: allow form field, no secret
  if (password !== document.getElementById("again").value) {
    error.textContent = "the two passwords differ";
    return;
  }
  post("/api/setup", { code, password }, error, setup.querySelector("button"));
});

// Forgotten: the backup code and a new password, in one step. The answer has the next code, shown once before the page is
// loaded. It is in this page's text alone, and goes from there when the page is left.
let wentOn = false;
document.getElementById("forgot").addEventListener("click", () => { wentOn = true; show("code-part"); });
document.getElementById("code-back").addEventListener("click", () => show("signin-part"));
const withCode = document.getElementById("with-code");
const newCode = document.getElementById("new-backup-code");
withCode.addEventListener("submit", (event) => {
  event.preventDefault();
  const error = document.getElementById("code-error");
  const chosen = document.getElementById("code-password").value;
  if (chosen !== document.getElementById("code-again").value) {
    error.textContent = "the two passwords differ";
    return;
  }
  post("/api/signin/backup-code", { code: document.getElementById("backup-code").value, new: chosen },
    error, withCode.querySelector("button"), (answer) => {
      withCode.reset();
      newCode.replaceChildren(...answer.code.split("-").flatMap((group, i) => (i ? ["-", document.createElement("wbr"), group] : [group])));
      show("new-code-part");
      document.querySelector("#new-code-part h1").focus();
    }, "No answer came from Workroom, so the password may have changed or not. Try to sign in with the new one first.");
});
document.getElementById("code-copy").addEventListener("click", async () => {
  let copied = false;
  // Only a page served with https, or on this computer, has the clipboard. Elsewhere the older way copies what is selected,
  // and where a browser refuses that too, it stays selected for the person.
  try { await navigator.clipboard.writeText(newCode.textContent); copied = true; } catch {
    getSelection().selectAllChildren(newCode);
    try { copied = document.execCommand("copy"); } catch { /* said below */ }
  }
  document.getElementById("code-copied").textContent = copied ? "Copied. Paste it into your password manager."
    : "This browser does not let the page copy. The code is selected: copy it yourself, or write it down.";
});
document.getElementById("code-done").addEventListener("click", () => location.reload());
addEventListener("pagehide", () => newCode.replaceChildren());

function show(part) {
  for (const id of ["signin-part", "code-part", "new-code-part", "setup-part", "waiting-part"]) {
    document.getElementById(id).hidden = id !== part;
  }
  // With a mouse, the cursor waits in the first field. On a touch screen a field that takes the focus by itself pulls the
  // keyboard up over the page before anything is read: the field waits for a tap there.
  const first = document.querySelector(`#${part} input`);
  if (first && matchMedia("(pointer: fine)").matches) first.focus();
}

fetch("/api/signin")
  .then((r) => r.json())
  .then((state) => {
    // The form for the password is there from the start: who went on from it before this answer came stays where they are.
    if (state.password_set) { if (!wentOn) show("signin-part"); }
    else show(code ? "setup-part" : "waiting-part");
  })
  .catch(() => {});
