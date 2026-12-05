const f = document.getElementById("profit"), out = document.getElementById("profit-out"), how = document.getElementById("profit-how"), msg = document.getElementById("profit-msg");
const PLAN = { basic: [39, 2.9], grow: [105, 2.7], advanced: [399, 2.5], plus: [2300, 2.25] };
const cents = (n) => Math.round(+(n * 100).toPrecision(12)) / 100 || 0;
const usd = (n) => (cents(n) < 0 ? "-$" : "$") + Math.abs(cents(n)).toLocaleString("en-US", { minimumFractionDigits: 2, maximumFractionDigits: 2 });
const pct = (n) => (Math.round(+(n * 1000).toPrecision(12)) / 10 || 0).toLocaleString("en-US", { maximumFractionDigits: 1 }) + "%";
const problem = (i) => {
  if (i.validity.badInput || i.value === "") return "must be a number.";
  if (+i.value < 0) return "cannot be below 0.";
  if (i.name === "value" && +i.value < 0.01) return "must be at least $0.01.";
  if (i.name === "orders" && (+i.value < 1 || !Number.isInteger(+i.value))) return "must be a whole number of at least 1.";
  if (+i.value > +i.max) return i.name === "refund" ? "cannot be above 100%." : "cannot be above " + (+i.max).toLocaleString("en-US") + ".";
  return "";
};
const calc = () => {
  let text = "";
  f.querySelectorAll("input").forEach((i) => {
    const p = problem(i);
    if (p) i.setAttribute("aria-invalid", "true"); else i.removeAttribute("aria-invalid");
    if (p && !text) text = i.dataset.n + " " + p;
  });
  if (msg.textContent !== text) msg.textContent = text;
  if (text) { out.innerHTML = how.textContent = ""; return; }
  const n = (k) => +f.elements[k].value, v = n("value"), orders = n("orders");
  const [plan, card] = PLAN[document.getElementById("plan").dataset.value];
  const fee = v * card / 100 + 0.3, refund = v * n("refund") / 100, ads = n("ads") / orders;
  const before = v - n("product") - n("ship") - fee - refund - plan / orders, profit = before - ads;
  const rows = [["Profit per order", usd(profit)], ["Profit per month", usd(profit * orders)], ["Margin", pct(profit / v)], ["Break-even ad spend per order", cents(before) > 0 ? usd(before) : "No room for ads"]];
  out.innerHTML = rows.map(([k, x]) => `<div><span class="dim">${k}</span><b>${x}</b></div>`).join("");
  how.textContent = `Per order: ${usd(v)} order - ${usd(n("product"))} product - ${usd(n("ship"))} shipping - ${usd(fee)} card fee - ${usd(refund)} refunds - ${usd(plan / orders)} plan - ${usd(ads)} ads = ${usd(profit)} profit. Each amount is rounded to the cent.`;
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
