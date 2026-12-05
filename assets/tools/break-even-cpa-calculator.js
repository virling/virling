const f = document.getElementById("cpa"), out = document.getElementById("cpa-out"), model = document.getElementById("model");
const usd = (n) => (n < 0 ? "-$" : "$") + Math.abs(n).toLocaleString("en-US", { minimumFractionDigits: 2, maximumFractionDigits: 2 });
const calc = () => {
  const sub = model.dataset.value === "sub";
  document.getElementById("value-label").textContent = sub ? "Monthly price ($)" : "Average order value ($)";
  document.getElementById("count-label").textContent = sub ? "Months retained" : "Orders per customer";
  const v = Math.max(+f.price.value, 0), m = Math.min(Math.max(+f.margin.value, 0), 100) / 100, c = Math.max(+f.count.value, 0);
  const hasT = f.profit.value.trim() !== "", t = Math.min(Math.max(+f.profit.value, 0), 100) / 100, rev = v * c;
  const rows = [["Revenue per customer", rev > 0 ? usd(rev) : "No data"], ["Break-even CPA", rev > 0 ? usd(rev * m) : "No data"]];
  rows.push([hasT ? "Target CPA at " + +(t * 100).toFixed(1) + "% profit" : "Target CPA", !hasT ? "Add a target margin" : rev <= 0 ? "No data" : t >= m ? "Not reachable at this margin" : usd(rev * (m - t))]);
  out.innerHTML = rows.map(([k, x]) => `<div><span class="dim">${k}</span><b>${x}</b></div>`).join("");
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
