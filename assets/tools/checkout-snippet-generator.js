const prov = document.getElementById("prov"), menu = document.getElementById("prov-menu"), items = [...menu.children], copy = document.getElementById("snip-copy");
const mark = (el) => { items.forEach((i) => i.classList.toggle("on", i === el)); menu.setAttribute("aria-activedescendant", el.id = "prov-" + el.dataset.value); };
const show = (open) => {
  menu.hidden = !open;
  prov.setAttribute("aria-expanded", String(open));
  if (open) { mark(items.find((i) => i.getAttribute("aria-selected") === "true")); menu.focus(); }
};
const pick = (el) => {
  items.forEach((i) => i.setAttribute("aria-selected", String(i === el)));
  prov.dataset.value = el.dataset.value;
  document.getElementById("prov-value").textContent = el.textContent;
  document.querySelectorAll(".tool [data-p]").forEach((p) => (p.hidden = p.dataset.p !== el.dataset.value));
  show(false);
  prov.focus();
};
prov.addEventListener("click", () => show(menu.hidden));
prov.addEventListener("keydown", (e) => { if (e.key === "ArrowDown" || e.key === "ArrowUp") { e.preventDefault(); show(true); } });
items.forEach((i) => { i.addEventListener("click", () => pick(i)); i.addEventListener("mousemove", () => mark(i)); });
menu.addEventListener("keydown", (e) => {
  const at = items.findIndex((i) => i.classList.contains("on"));
  if (e.key === "ArrowDown" || e.key === "ArrowUp") { e.preventDefault(); mark(items[(at + (e.key === "ArrowDown" ? 1 : items.length - 1)) % items.length]); }
  else if (e.key === "Enter" || e.key === " ") { e.preventDefault(); pick(items[at]); }
  else if (e.key === "Escape" || e.key === "Tab") { show(false); prov.focus(); }
});
document.addEventListener("click", (e) => { if (!menu.hidden && !e.target.closest(".tool-pick")) show(false); });
copy.addEventListener("click", async () => { await navigator.clipboard.writeText(document.querySelector(`pre[data-p="${prov.dataset.value}"]`).textContent); copy.textContent = "Copied"; setTimeout(() => (copy.textContent = "Copy"), 1500); });
