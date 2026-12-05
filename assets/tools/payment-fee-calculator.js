const f = document.getElementById("fees"), out = document.getElementById("fees-out");
const kind = document.getElementById("kind"), menu = document.getElementById("kind-menu"), items = [...menu.children];
const P = [
  ["Stripe", "stripe", 2.9, 0.3, 1.5, 0.7, false],
  ["Paddle", "paddle", 5, 0.5, 0, 0, true],
  ["Lemon Squeezy", "lemonsqueezy", 5, 0.5, 0, 0, true],
  ["Polar", "polar", 5, 0.5, 1.5, 0, true],
  ["Dodo Payments", "dodo", 4, 0.4, 1.5, 0.5, true],
  ["Creem", "creem", 3.9, 0.4, 0, 0, true],
];
const usd = (n) => "$" + n.toLocaleString("en-US", { minimumFractionDigits: 2, maximumFractionDigits: 2 });
const calc = () => {
  const price = +f.price.value, sales = +f.sales.value, intl = Math.min(+f.intl.value, 100) / 100, sub = kind.dataset.value === "sub";
  const rows = P.map(([name, icon, pct, fixed, abroad, billing, tax]) => {
    const fee = price * (pct + abroad * intl + (sub ? billing : 0)) / 100 + fixed;
    return { name, icon, tax, fee, keep: (price - fee) * sales };
  }).sort((a, b) => (b.name === "Stripe") - (a.name === "Stripe") || a.fee - b.fee);
  out.innerHTML = rows.map((r) => `<tr><th scope="row"><img src="/assets/icons/${r.icon}.svg" width="16" height="16" alt="" style="vertical-align:-3px;margin-right:6px">${r.name}</th><td>${usd(r.fee)}</td><td>${price > 0 ? (r.fee / price * 100).toFixed(1) + "%" : "No data"}</td><td>${usd(r.keep)}</td><td>${r.tax ? "Yes" : "No"}</td></tr>`).join("");
};
const mark = (el) => { items.forEach((i) => i.classList.toggle("on", i === el)); menu.setAttribute("aria-activedescendant", el.id = "kind-" + el.dataset.value); };
const show = (open) => {
  menu.hidden = !open;
  kind.setAttribute("aria-expanded", String(open));
  if (open) { mark(items.find((i) => i.getAttribute("aria-selected") === "true")); menu.focus(); }
};
const pick = (el) => {
  items.forEach((i) => i.setAttribute("aria-selected", String(i === el)));
  kind.dataset.value = el.dataset.value;
  document.getElementById("kind-value").textContent = el.textContent;
  show(false);
  kind.focus();
  calc();
};
kind.addEventListener("click", () => show(menu.hidden));
kind.addEventListener("keydown", (e) => { if (e.key === "ArrowDown" || e.key === "ArrowUp") { e.preventDefault(); show(true); } });
items.forEach((i) => { i.addEventListener("click", () => pick(i)); i.addEventListener("mousemove", () => mark(i)); });
menu.addEventListener("keydown", (e) => {
  const at = items.findIndex((i) => i.classList.contains("on"));
  if (e.key === "ArrowDown" || e.key === "ArrowUp") { e.preventDefault(); mark(items[(at + (e.key === "ArrowDown" ? 1 : items.length - 1)) % items.length]); }
  else if (e.key === "Enter" || e.key === " ") { e.preventDefault(); pick(items[at]); }
  else if (e.key === "Escape" || e.key === "Tab") { show(false); kind.focus(); }
});
document.addEventListener("click", (e) => { if (!menu.hidden && !e.target.closest(".tool-pick")) show(false); });
f.addEventListener("input", calc);
calc();
