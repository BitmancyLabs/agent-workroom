// The page shown while Workroom's database is not ready (api/starting.rs): in the app's colours, and asked for again
// every few seconds, so that Workroom itself opens at the address the person was on.
"use strict";

{
  let choice = null;
  try { choice = localStorage.getItem("workroom.theme"); } catch { /* private mode */ }
  const dark = choice === "dark" || (choice !== "light" && matchMedia("(prefers-color-scheme: dark)").matches);
  if (choice === "light" || choice === "dark") document.documentElement.dataset.theme = choice;
  document.documentElement.classList.toggle("dark", dark);
}

// Asked first: a reload while nothing answers would leave the browser's own error page, which never asks again.
setInterval(async () => {
  try {
    const answer = await fetch("/api/signin", { signal: AbortSignal.timeout(10_000) });
    const words = await answer.json();
    if (answer.status !== 503 || words.error !== document.querySelector("main").dataset.said) location.reload();
  } catch { /* out of reach: asked again */ }
}, 2000);
