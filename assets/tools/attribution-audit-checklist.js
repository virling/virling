const KEY = "virling-attribution-checklist", boxes = [...document.querySelectorAll(".ck-list input")], status = document.getElementById("ck-status"), copy = document.getElementById("ck-copy");
let saved = [];
try { saved = JSON.parse(localStorage.getItem(KEY)) || []; } catch {}
boxes.forEach((b) => (b.checked = saved.includes(b.id)));
const save = () => {
  const on = boxes.filter((b) => b.checked).map((b) => b.id);
  try { localStorage.setItem(KEY, JSON.stringify(on)); } catch {}
  status.textContent = on.length + " of " + boxes.length + " done";
};
document.querySelector(".ck").addEventListener("change", save);
const md = () => ["# Revenue attribution audit checklist", ...[...document.querySelectorAll(".ck h2")].map((h) => "\n## " + h.textContent + "\n\n" + [...h.nextElementSibling.querySelectorAll("input")].map((b) => "- [" + (b.checked ? "x" : " ") + "] " + b.nextElementSibling.textContent.replace(/\s+/g, " ").trim()).join("\n"))].join("\n") + "\n";
copy.addEventListener("click", async () => { await navigator.clipboard.writeText(md()); copy.textContent = "Copied"; setTimeout(() => (copy.textContent = "Copy as Markdown"), 1500); });
document.getElementById("ck-print").addEventListener("click", () => window.print());
document.getElementById("ck-reset").addEventListener("click", () => { boxes.forEach((b) => (b.checked = false)); save(); });
save();
