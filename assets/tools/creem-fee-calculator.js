const f = document.getElementById("fees"), out = document.getElementById("fees-out");
const usd = (n) => (n < 0 ? "-$" : "$") + Math.abs(n).toLocaleString("en-US", { minimumFractionDigits: 2, maximumFractionDigits: 2 });
const calc = () => {
  const price = +f.price.value, sales = +f.sales.value, intl = Math.min(Math.max(+f.intl.value, 0), 100) / 100, sub = document.getElementById("kind").dataset.value === "sub";
  const fee = price > 0 ? price * (+f.pct.value + +f.intlx.value * intl + (sub ? +f.subx.value : 0)) / 100 + +f.fix.value : 0, month = fee * sales, gross = price * sales;
  const rows = [["Creem fee per sale", usd(fee)], ["Creem fees per month", usd(month)], ["Net payout per month", usd(gross - month)], ["Share of sales", gross > 0 ? (month / gross * 100).toFixed(1) + "%" : "No data"]];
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
