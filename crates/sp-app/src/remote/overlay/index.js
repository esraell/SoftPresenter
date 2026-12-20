"use strict";
// The list of overlay pages: Copy puts a page's address on the clipboard.
(() => {
  for (const key of document.querySelectorAll("button[data-copy]")) {
    key.addEventListener("click", async () => {
      const field = document.getElementById(key.dataset.copy);
      if (!field) return;
      try {
        await navigator.clipboard.writeText(field.value);
      } catch {
        field.select();
        document.execCommand("copy");
      }
      const words = key.textContent;
      key.textContent = key.dataset.done || words;
      setTimeout(() => (key.textContent = words), 1200);
    });
  }
  for (const field of document.querySelectorAll(".item input")) field.addEventListener("focus", () => field.select());
})();
