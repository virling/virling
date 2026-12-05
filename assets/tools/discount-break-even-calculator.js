const f = document.getElementById("db"), out = document.getElementById("db-out"), mode = document.getElementById("mode");
const usd = (n) => (n < 0 ? "-$" : "$") + Math.abs(n).toLocaleString("en-US", { minimumFractionDigits: 2, maximumFractionDigits: 2 });
const pc = (x) => +(x * 100).toFixed(1) + "%";
const num = (x) => Math.ceil(x - 1e-9).toLocaleString("en-US");
let last = "cost";
const calc = () => {
  const n = (k) => Math.max(+f.elements[k].value || 0, 0), p = n("price"), margin = mode.dataset.value === "margin";
  if (mode.dataset.value !== last && f.cost.value.trim() !== "" && p > 0) f.cost.value = +(margin ? (p - n("cost")) / p * 100 : p * (1 - Math.min(n("cost"), 100) / 100)).toFixed(2);
  last = mode.dataset.value;
  document.getElementById("cost-label").textContent = margin ? "Gross margin (%)" : "Unit cost ($)";
  const m = margin ? Math.min(n("cost"), 100) / 100 : p > 0 ? (p - n("cost")) / p : 0, c = p * (1 - m);
  const d = Math.min(n("disc"), 100) / 100, u = n("units"), l = n("lift") / 100, ok = p > 0 && m > d;
  const before = p - c, after = p * (1 - d) - c, base = u * before, at = u * (1 + l) * after;
  const rows = [["Break-even sales lift", p <= 0 ? "No data" : ok ? pc(d / (m - d)) : "Not reachable at this margin"], ["Units to break even", !ok || u <= 0 ? "No data" : num(u * m / (m - d))], ["Profit per unit", p > 0 ? usd(before) + " to " + usd(after) : "No data"], ["Gross profit at full price", p > 0 && u > 0 ? usd(base) : "No data"], ["Gross profit at " + pc(l) + " lift", p > 0 && u > 0 ? usd(at) + " (" + (at >= base ? "+" : "") + usd(at - base) + ")" : "No data"]];
  out.innerHTML = rows.map(([k, x]) => `<div><span class="dim">${k}</span><b>${x}</b></div>`).join("");
  document.getElementById("db-m").textContent = p > 0 ? pc(m) : "No data";
  document.getElementById("db-rows").innerHTML = [0.1, 0.2, 0.3, 0.4, 0.5].map((x) => {
    const r = m > x;
    return `<tr><th scope="row">${pc(x)}</th><td>${p > 0 ? usd(p * (m - x)) : "No data"}</td><td>${p <= 0 ? "No data" : r ? pc(x / (m - x)) : "Not reachable"}</td><td>${r && p > 0 && u > 0 ? num(u * m / (m - x)) : "No data"}</td></tr>`;
  }).join("");
};
for (const box of document.querySelectorAll("[data-select]")) {
  const btn = box.querySelector("button"), menu = box.querySelector("ul"), items = [...menu.children];
  const mark = (el) => { items.forEach((i) => i.classList.toggle("on", i === el)); menu.setAttribute("aria-activedescendant", el.id = btn.id + "-" + el.dataset.value); };
  const show = (open) => {
    menu.hidden = !open;
    btn.setAttribute("aria-expanded", String(open));
    if (open) { mark(items.find((i) => i.getAttribute("aria-selected") === "true")); menu.focus(); }
  };
  const pick = (el) => {
    items.forEach((i) => i.setAttribute("aria-selected", String(i === el)));
    btn.dataset.value = el.dataset.value;
    btn.querySelector("span").textContent = el.textContent;
    show(false);
    btn.focus();
    calc();
  };
  btn.addEventListener("click", () => show(menu.hidden));
  btn.addEventListener("keydown", (e) => { if (e.key === "ArrowDown" || e.key === "ArrowUp") { e.preventDefault(); show(true); } });
  items.forEach((i) => { i.addEventListener("click", () => pick(i)); i.addEventListener("mousemove", () => mark(i)); });
  menu.addEventListener("keydown", (e) => {
    const at = items.findIndex((i) => i.classList.contains("on"));
    if (e.key === "ArrowDown" || e.key === "ArrowUp") { e.preventDefault(); mark(items[(at + (e.key === "ArrowDown" ? 1 : items.length - 1)) % items.length]); }
    else if (e.key === "Enter" || e.key === " ") { e.preventDefault(); pick(items[at]); }
    else if (e.key === "Escape" || e.key === "Tab") { show(false); btn.focus(); }
  });
  document.addEventListener("click", (e) => { if (!menu.hidden && !box.contains(e.target)) show(false); });
}
f.addEventListener("input", calc);
f.addEventListener("submit", (e) => e.preventDefault());
calc();
