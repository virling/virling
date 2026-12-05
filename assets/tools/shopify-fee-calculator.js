const f = document.getElementById("fees"), out = document.getElementById("fees-out");
const PLAN = { basic: [39, 2.9, 2], grow: [105, 2.7, 1], advanced: [399, 2.5, 0.6], plus: [2300, 2.25, 0.2] };
const usd = (n) => (n < 0 ? "-$" : "$") + Math.abs(n).toLocaleString("en-US", { minimumFractionDigits: 2, maximumFractionDigits: 2 });
const calc = () => {
  const price = +f.price.value, orders = +f.orders.value, intl = Math.min(+f.intl.value, 100) / 100;
  const [plan, card, tx] = PLAN[document.getElementById("plan").dataset.value], sp = document.getElementById("pay").dataset.value === "sp";
  const fee = price > 0 ? (sp ? price * (card + intl) / 100 + 0.3 : price * (tx + +f.gwpct.value) / 100 + +f.gwfix.value) : 0;
  const month = fee * orders + plan, sales = price * orders;
  const rows = [["Fees per order", usd(fee)], ["Fees per month, with the plan", usd(month)], ["Net revenue per month", usd(sales - month)], ["Share of sales", sales > 0 ? (month / sales * 100).toFixed(1) + "%" : "No data"]];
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
calc();
