const f = document.getElementById("rr"), out = document.getElementById("rr-out"), warn = document.getElementById("rr-warn"), how = document.getElementById("rr-how");
const m = document.getElementById("p"), menu = document.getElementById("p-menu"), items = [...menu.children];
const usd = (n) => { const a = Math.abs(n), d = a < 100 ? 2 : 0; return (n < 0 ? "-$" : "$") + a.toLocaleString("en-US", { minimumFractionDigits: d, maximumFractionDigits: d }); };
const pct = (n) => (n * 100).toLocaleString("en-US", { maximumFractionDigits: 1 }) + "%";
const calc = () => {
  const k = +m.dataset.value, per = m.textContent.trim().toLowerCase(), rev = Math.max(0, +f.elements.rev.value), s = Math.min(100, Math.max(0, +f.elements.once.value)) / 100;
  const all = rev * k, rec = rev * (1 - s) * k, once = all - rec;
  out.innerHTML = [["Annual run rate", usd(all)], ["Recurring run rate", usd(rec)], ["One-time revenue per year", usd(once)], ["Recurring revenue this " + per, usd(rev * (1 - s))]].map(([a, x]) => `<div><span class="dim">${a}</span><b>${x}</b></div>`).join("");
  warn.textContent = once > 0
    ? (rec > 0 ? `One-time revenue inflates run rate by ${usd(once)}, ${pct(once / rec)} above what recurs. Run rate assumes every ${per} repeats, one-off sales included; quote the recurring run rate when you mean revenue you can count on.` : "All of this revenue is one-time, so none of the run rate is expected to recur.")
    : "";
  warn.hidden = !warn.textContent;
  how.textContent = `Annual run rate is ${usd(rev)} of revenue this ${per} times ${k}. Recurring run rate leaves out the ${pct(s)} that was one-time: ${usd(rev * (1 - s))} times ${k}.`;
};
const mark = (el) => { items.forEach((i) => i.classList.toggle("on", i === el)); menu.setAttribute("aria-activedescendant", el.id = "p-" + el.dataset.value); };
const show = (open) => {
  menu.hidden = !open;
  m.setAttribute("aria-expanded", String(open));
  if (open) { mark(items.find((i) => i.getAttribute("aria-selected") === "true")); menu.focus(); }
};
const pick = (el) => {
  items.forEach((i) => i.setAttribute("aria-selected", String(i === el)));
  m.dataset.value = el.dataset.value;
  document.getElementById("p-value").textContent = el.textContent;
  document.getElementById("rev-label").textContent = `Revenue this ${el.textContent.toLowerCase()} ($)`;
  show(false);
  m.focus();
  calc();
};
m.addEventListener("click", () => show(menu.hidden));
m.addEventListener("keydown", (e) => { if (e.key === "ArrowDown" || e.key === "ArrowUp") { e.preventDefault(); show(true); } });
items.forEach((i) => { i.addEventListener("click", () => pick(i)); i.addEventListener("mousemove", () => mark(i)); });
menu.addEventListener("keydown", (e) => {
  const at = items.findIndex((i) => i.classList.contains("on"));
  if (e.key === "ArrowDown" || e.key === "ArrowUp") { e.preventDefault(); mark(items[(at + (e.key === "ArrowDown" ? 1 : items.length - 1)) % items.length]); }
  else if (e.key === "Enter" || e.key === " ") { e.preventDefault(); pick(items[at]); }
  else if (e.key === "Escape" || e.key === "Tab") { show(false); m.focus(); }
});
document.addEventListener("click", (e) => { if (!menu.hidden && !e.target.closest(".tool-pick")) show(false); });
f.addEventListener("input", calc);
f.addEventListener("submit", (e) => e.preventDefault());
calc();
