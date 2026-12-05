const f = document.getElementById("fees"), out = document.getElementById("fees-out");
const money = (n) => n.toLocaleString("en-US", { style: "currency", currency: "USD" });
const val = (id) => document.getElementById(id).dataset.value;
const plans = { starter: [5, 50], pro: [3.8, 40], growth: [3.6, 35], scale: [3.4, 30], early: [4, 40] };
const calc = () => {
  const price = Math.max(+f.price.value, 0), total = price * (1 + Math.max(+f.tax.value, 0) / 100), [rate, fixed] = plans[val("plan")];
  const pct = +(rate + +val("card") + (val("plan") === "early" ? +val("kind") : 0)).toFixed(1);
  const fee = price > 0 ? Math.round(total * pct + fixed + 1e-6) / 100 : 0;
  const rows = [["Polar fee", money(fee)], ["Rate applied", pct + "% + " + money(fixed / 100)], ["Payout", money(price - fee)], ["Effective rate", price > 0 ? (fee / price * 100).toFixed(1) + "%" : "No data"]];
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
