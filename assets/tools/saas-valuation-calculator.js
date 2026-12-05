const f = document.getElementById("val"), out = document.getElementById("val-out"), how = document.getElementById("val-how"), grid = document.getElementById("val-grid");
const m = document.getElementById("m"), menu = document.getElementById("m-menu"), items = [...menu.children];
const usd = (n) => { const a = Math.abs(n), d = a < 100 ? 2 : 0; return (n < 0 ? "-$" : "$") + a.toLocaleString("en-US", { minimumFractionDigits: d, maximumFractionDigits: d }); };
const pct = (n) => (n * 100).toLocaleString("en-US", { maximumFractionDigits: 1 }) + "%";
const x = (n) => n.toLocaleString("en-US", { maximumFractionDigits: 2 }) + "×";
const calc = () => {
  const e = f.elements, rev = +e.rev.value, arr = m.dataset.value === "arr" ? rev : rev * 12;
  const g = +e.growth.value / 100, c = +e.churn.value / 100, a = +e.lo.value, b = +e.hi.value;
  const lo = Math.min(a, b), hi = Math.max(a, b), fwd = arr * (1 + g), ok = arr > 0 && lo >= 0 && g >= -1, cok = c >= 0 && c <= 1;
  out.innerHTML = [["ARR now", usd(arr)], ["Low valuation", ok ? usd(arr * lo) : "No data"], ["High valuation", ok ? usd(arr * hi) : "No data"], ["ARR in 12 months", ok ? usd(fwd) : "No data"], ["Range on ARR in 12 months", ok ? `${usd(fwd * lo)} to ${usd(fwd * hi)}` : "No data"], ["Revenue lost to churn in a year", cok ? pct(1 - Math.pow(1 - c, 12)) : "No data"]].map(([k, v]) => `<div><span class="dim">${k}</span><b>${v}</b></div>`).join("");
  how.textContent = ok
    ? `ARR of ${usd(arr)} times ${x(lo)} to ${x(hi)} gives ${usd(arr * lo)} to ${usd(arr * hi)}. Growing ${pct(g)} for a year takes ARR to ${usd(fwd)}, valued with the same multiples.${cok ? ` At ${pct(c)} churn a month, ${pct(1 - Math.pow(1 - c, 12))} of today's revenue is lost within a year unless replaced.` : ""}`
    : "Enter revenue above 0, multiples of 0 or more, and growth above -100% to see the valuation range.";
  const ms = [lo, (lo + hi) / 2, hi], heads = grid.tHead.rows[0].cells;
  ms.forEach((n, i) => { heads[i + 2].textContent = `${["Low", "Middle", "High"][i]} (${x(n)})`; });
  for (const r of grid.tBodies[0].rows) [1, ...ms].forEach((n, i) => { r.cells[i + 1].textContent = ok ? usd(arr * r.dataset.k * n) : "No data"; });
};
const mark = (el) => { items.forEach((i) => i.classList.toggle("on", i === el)); menu.setAttribute("aria-activedescendant", el.id = "m-" + el.dataset.value); };
const show = (open) => {
  menu.hidden = !open;
  m.setAttribute("aria-expanded", String(open));
  if (open) { mark(items.find((i) => i.getAttribute("aria-selected") === "true")); menu.focus(); }
};
const pick = (el) => {
  const was = m.dataset.value, v = el.dataset.value, r = f.elements.rev;
  items.forEach((i) => i.setAttribute("aria-selected", String(i === el)));
  m.dataset.value = v;
  document.getElementById("m-value").textContent = el.textContent;
  document.getElementById("rev-name").textContent = v === "arr" ? "Current ARR ($)" : "Current MRR ($)";
  if (was !== v && r.value !== "") r.value = +(v === "arr" ? +r.value * 12 : +r.value / 12).toFixed(2);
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
