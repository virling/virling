const f = document.getElementById("r40"), out = document.getElementById("r40-out"), read = document.getElementById("r40-read");
const r = document.getElementById("r"), menu = document.getElementById("r-menu"), items = [...menu.children];
const pct = (n) => (Math.round(n * 10) / 10).toLocaleString("en-US") + "%";
const pts = (n) => { const v = Math.round(n * 10) / 10; return (v > 0 ? "+" : "") + v.toLocaleString("en-US") + " points"; };
const calc = () => {
  const name = r.dataset.value === "fcf" ? "free cash flow margin" : "EBITDA margin";
  const ok = f.g.value !== "" && f.m.value !== "", g = +f.g.value, m = +f.m.value, s = g + m;
  const rows = [];
  rows.push(["Rule of 40 score", ok ? pct(s) : "No data"]);
  rows.push(["Points from 40", ok ? pts(s - 40) : "No data"]);
  rows.push(["Margin needed at this growth", ok ? pct(40 - g) : "No data"]);
  rows.push(["Growth needed at this margin", ok ? pct(40 - m) : "No data"]);
  out.innerHTML = rows.map(([n, x]) => `<div><span class="dim">${n}</span><b>${x}</b></div>`).join("");
  read.textContent = !ok ? "Enter your growth rate and profit margin to see the score."
    : s >= 40 ? `Passes: ${pct(g)} growth plus a ${pct(m)} ${name} is ${pct(s)}, at or above 40.`
    : `Falls short: ${pct(g)} growth plus a ${pct(m)} ${name} is ${pct(s)}, ${pct(40 - s)} below 40.`;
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
  document.getElementById("m-label").textContent = el.textContent + " (%)";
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
