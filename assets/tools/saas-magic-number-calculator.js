const f = document.getElementById("magic"), out = document.getElementById("magic-out"), read = document.getElementById("magic-read");
const r = document.getElementById("r"), menu = document.getElementById("r-menu"), items = [...menu.children];
const usd = (n) => { const a = Math.abs(n), d = a < 100 ? 2 : 0; return (n < 0 ? "-$" : "$") + a.toLocaleString("en-US", { minimumFractionDigits: d, maximumFractionDigits: d }); };
const calc = () => {
  const k = +r.dataset.value, now = +f.now.value, prev = +f.prev.value, sm = +f.sm.value;
  const ok = sm > 0 && (now > 0 || prev > 0), g = (now - prev) * k, m = g / sm;
  const rows = [];
  rows.push(["Magic number", ok ? m.toFixed(2) : "No data"]);
  rows.push(["New annual revenue", now > 0 || prev > 0 ? usd(g) : "No data"]);
  rows.push(["Spend per $1 of new annual revenue", ok && m > 0 ? usd(sm / g) : "No data"]);
  rows.push(["Months of new revenue to repay spend", ok && m > 0 ? (12 / m).toFixed(1) + " months" : "No data"]);
  out.innerHTML = rows.map(([n, x]) => `<div><span class="dim">${n}</span><b>${x}</b></div>`).join("");
  read.textContent = !ok ? "Enter both quarters and last quarter's spend to see the magic number."
    : m > 0 ? `Each $1 of sales and marketing last quarter added ${usd(m)} of annual revenue this quarter.`
    : "Revenue did not grow this quarter, so last quarter's spend added no net new annual revenue.";
};
const mark = (el) => { items.forEach((i) => i.classList.toggle("on", i === el)); menu.setAttribute("aria-activedescendant", el.id = "r-" + el.dataset.value); };
const show = (open) => {
  menu.hidden = !open;
  r.setAttribute("aria-expanded", String(open));
  if (open) { mark(items.find((i) => i.getAttribute("aria-selected") === "true")); menu.focus(); }
};
const pick = (el) => {
  items.forEach((i) => i.setAttribute("aria-selected", String(i === el)));
  r.dataset.value = el.dataset.value;
  document.getElementById("r-value").textContent = el.textContent;
  const arr = el.dataset.value === "1";
  document.getElementById("now-label").textContent = arr ? "ARR at end of this quarter ($)" : "Revenue this quarter ($)";
  document.getElementById("prev-label").textContent = arr ? "ARR at end of last quarter ($)" : "Revenue last quarter ($)";
  show(false);
  r.focus();
  calc();
};
r.addEventListener("click", () => show(menu.hidden));
r.addEventListener("keydown", (e) => { if (e.key === "ArrowDown" || e.key === "ArrowUp") { e.preventDefault(); show(true); } });
items.forEach((i) => { i.addEventListener("click", () => pick(i)); i.addEventListener("mousemove", () => mark(i)); });
menu.addEventListener("keydown", (e) => {
  const at = items.findIndex((i) => i.classList.contains("on"));
  if (e.key === "ArrowDown" || e.key === "ArrowUp") { e.preventDefault(); mark(items[(at + (e.key === "ArrowDown" ? 1 : items.length - 1)) % items.length]); }
  else if (e.key === "Enter" || e.key === " ") { e.preventDefault(); pick(items[at]); }
  else if (e.key === "Escape" || e.key === "Tab") { show(false); r.focus(); }
});
document.addEventListener("click", (e) => { if (!menu.hidden && !e.target.closest(".tool-pick")) show(false); });
f.addEventListener("input", calc);
f.addEventListener("submit", (e) => e.preventDefault());
calc();
