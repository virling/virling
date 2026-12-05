const f = document.getElementById("am"), out = document.getElementById("am-out");
const n = document.getElementById("n"), menu = document.getElementById("n-menu"), items = [...menu.children];
const usd = (x) => "$" + x.toLocaleString("en-US", { minimumFractionDigits: 2, maximumFractionDigits: 2 });
const esc = (s) => s.replace(/[&<>"]/g, (c) => "&#" + c.charCodeAt(0) + ";");
const models = [["Last non-direct", "Virling default"], ["First touch", "in Virling"], ["Last touch", "in Virling"], ["Linear", "comparison only"], ["Position-based", "comparison only"]];
const shares = (t) => {
  const k = t.length, last = k - 1, direct = t.map((c) => c === "Direct");
  const lnd = direct.lastIndexOf(false), one = (i) => t.map((_, j) => (j === i ? 1 : 0));
  return [
    one(lnd < 0 ? last : lnd),
    one(0),
    one(last),
    t.map(() => 1 / k),
    t.map((_, j) => (k === 2 ? 0.5 : j === 0 || j === last ? 0.4 : 0.2 / (k - 2))),
  ];
};
const calc = () => {
  const k = +n.dataset.value, amount = Math.max(+f.amount.value || 0, 0);
  const t = [];
  for (let i = 1; i <= 6; i++) {
    f["t" + i].parentElement.style.display = i > k ? "none" : "";
    const c = f["t" + i].value.trim() || "Touchpoint " + i;
    if (i <= k) t.push(c.toLowerCase() === "direct" ? "Direct" : c);
  }
  const s = shares(t), names = [...new Set(t)];
  const credit = (m, c) => t.reduce((a, x, j) => a + (x === c ? s[m][j] : 0), 0) * amount;
  out.innerHTML = "<thead><tr><th>Channel</th>" + models.map(([m, d]) => `<th>${m}<br><small class="dim">${d}</small></th>`).join("") + "</tr></thead><tbody>"
    + names.map((c) => `<tr><th>${esc(c)}</th>` + models.map((_, m) => `<td>${usd(credit(m, c))}</td>`).join("") + "</tr>").join("")
    + "<tr><th>Total</th>" + models.map(() => `<td><b>${usd(amount)}</b></td>`).join("") + "</tr></tbody>";
};
const mark = (el) => { items.forEach((i) => i.classList.toggle("on", i === el)); menu.setAttribute("aria-activedescendant", el.id = "n-" + el.dataset.value); };
const show = (open) => {
  menu.hidden = !open;
  n.setAttribute("aria-expanded", String(open));
  if (open) { mark(items.find((i) => i.getAttribute("aria-selected") === "true")); menu.focus(); }
};
const pick = (el) => {
  items.forEach((i) => i.setAttribute("aria-selected", String(i === el)));
  n.dataset.value = el.dataset.value;
  document.getElementById("n-value").textContent = el.textContent;
  show(false);
  n.focus();
  calc();
};
n.addEventListener("click", () => show(menu.hidden));
n.addEventListener("keydown", (e) => { if (e.key === "ArrowDown" || e.key === "ArrowUp") { e.preventDefault(); show(true); } });
items.forEach((i) => { i.addEventListener("click", () => pick(i)); i.addEventListener("mousemove", () => mark(i)); });
menu.addEventListener("keydown", (e) => {
  const at = items.findIndex((i) => i.classList.contains("on"));
  if (e.key === "ArrowDown" || e.key === "ArrowUp") { e.preventDefault(); mark(items[(at + (e.key === "ArrowDown" ? 1 : items.length - 1)) % items.length]); }
  else if (e.key === "Enter" || e.key === " ") { e.preventDefault(); pick(items[at]); }
  else if (e.key === "Escape" || e.key === "Tab") { show(false); n.focus(); }
});
document.addEventListener("click", (e) => { if (!menu.hidden && !e.target.closest(".tool-pick")) show(false); });
f.addEventListener("input", calc);
f.addEventListener("submit", (e) => e.preventDefault());
calc();
