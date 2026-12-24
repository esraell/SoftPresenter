"use strict";
// The page a browser source shows before it is paired: the code opened at the computer is typed
// here once (in the streaming program's Interact window), and the browser keeps the cookie it is
// answered with. The card goes away by itself after a few minutes, so a source that was forgotten
// never leaves it on air.
(() => {
  const card = document.getElementById("pair");
  const form = document.getElementById("form");
  const field = document.getElementById("code");
  const said = document.getElementById("said");
  const key = form.querySelector("button");
  const HIDE_AFTER_MS = 180000;
  let hide = setTimeout(() => card.classList.add("gone"), HIDE_AFTER_MS);
  const digits = () => field.value.replace(/\D/g, "").slice(0, 6);
  field.addEventListener("input", () => {
    field.value = digits();
    key.disabled = digits().length !== 6;
    clearTimeout(hide);
    hide = setTimeout(() => card.classList.add("gone"), HIDE_AFTER_MS);
  });
  form.addEventListener("submit", async (event) => {
    event.preventDefault();
    if (digits().length !== 6) return;
    key.disabled = true;
    said.textContent = "";
    try {
      const answer = await fetch("/api/overlay/pair", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ code: digits(), name: card.dataset.name || "" }),
        credentials: "same-origin",
      });
      if (answer.ok) {
        location.reload();
        return;
      }
      let text = card.dataset.failed || "";
      try {
        text = (await answer.json()).text || text;
      } catch {
        // A refusal in plain words is for a program's author: the page says its own.
      }
      said.textContent = text;
    } catch {
      said.textContent = card.dataset.failed || "";
    }
    field.select();
    key.disabled = false;
  });
  field.focus();
})();
