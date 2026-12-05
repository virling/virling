const f = document.getElementById("ltv"), body = document.getElementById("ltv-rows"), sum = document.getElementById("ltv-sum");
const r = document.getElementById("mode"), menu = document.getElementById("mode-menu"), items = [...menu.children];
const usd = (n) => { const a = Math.abs(n), d = a < 100 ? 2 : 0; return (n < 0 ? "-$" : "$") + a.toLocaleString("en-US", { minimumFractionDigits: d, maximumFractionDigits: d }); };
const num = (n) => n.toLocaleString("en-US", { maximumFractionDigits: 1 });
const cols = [["arpu", "ARPU per month", "s", "0.01"], ["churn", "monthly churn", "s", "0.1"], ["aov", "order value", "e", "0.01"], ["buys", "purchases per year", "e", "0.1"], ["years", "years retained", "e", "0.1"]];
[["Organic search", 45, 3, 55, 2.4, 3], ["Paid search", 55, 6, 70, 1.5, 2], ["Referral", 50, 2.5, 60, 3, 4], ["", 0, 0, 0, 0, 0], ["", 0, 0, 0, 0, 0], ["", 0, 0, 0, 0, 0]].forEach(([name, ...v], n) => {
  const tr = document.createElement("tr"), th = document.createElement("th"), i = document.createElement("input");
  th.scope = "row"; i.name = "name"; i.type = "text"; i.value = name; i.placeholder = "Channel " + (n + 1); i.setAttribute("aria-label", "Channel " + (n + 1) + " name");
  th.append(i); tr.append(th);
  cols.forEach(([k, t, m, step], j) => {
    const td = document.createElement("td"), x = document.createElement("input");
    td.dataset[m] = ""; x.name = k; x.type = "number"; x.min = "0"; x.step = step; x.value = v[j]; x.setAttribute("aria-label", "Channel " + (n + 1) + " " + t);
    td.append(x); tr.append(td);
  });
  const out = document.createElement("td");
  out.dataset.ltv = ""; tr.append(out);
  body.append(tr);
});
const val = (el, k) => +el.querySelector(`[name=${k}]`).value;
const ltv = (el, mode, m) => (mode === "s" ? (val(el, "churn") > 0 ? (val(el, "arpu") * m) / (val(el, "churn") / 100) : 0) : val(el, "aov") * val(el, "buys") * val(el, "years") * m);
const calc = () => {
  const mode = r.dataset.value, m = Math.min(+f.elements.margin.value, 100) / 100;
  f.querySelectorAll("[data-s]").forEach((el) => (el.style.display = mode === "s" ? "" : "none"));
  f.querySelectorAll("[data-e]").forEach((el) => (el.style.display = mode === "e" ? "" : "none"));
  const life = ltv(f, mode, 1), churn = val(f, "churn") / 100;
  const stats = mode === "s"
    ? [["LTV (gross profit)", churn > 0 ? usd(life * m) : "No data"], ["Lifetime revenue", churn > 0 ? usd(life) : "No data"], ["Average lifetime", churn > 0 ? num(1 / churn) + " months" : "No data"], ["Gross profit per month", usd(val(f, "arpu") * m)]]
    : [["LTV (gross profit)", usd(life * m)], ["Lifetime revenue", usd(life)], ["Orders per customer", num(val(f, "buys") * val(f, "years"))], ["Revenue per year", usd(val(f, "aov") * val(f, "buys"))]];
  let best = null;
  const rows = [...body.rows].map((tr) => ({ tr, name: tr.querySelector("[name=name]").value.trim(), v: ltv(tr, mode, m) }));
  rows.forEach((x) => { if (x.v > 0 && (!best || x.v > best.v)) best = x; });
  rows.forEach((x) => {
    x.tr.style.background = x === best ? "var(--revenue-soft)" : "";
    x.tr.querySelector("[data-ltv]").innerHTML = (x.v > 0 ? usd(x.v) : "No data") + (x === best ? ' <span class="dim">highest</span>' : "");
  });
  stats.push(["Highest LTV channel", best ? (best.name || "Unnamed channel").replace(/[&<>"]/g, (c) => "&#" + c.charCodeAt(0) + ";") : "No data"]);
  sum.innerHTML = stats.map(([n, x]) => `<div><span class="dim">${n}</span><b>${x}</b></div>`).join("");
};
const mark = (el) => { items.forEach((i) => i.classList.toggle("on", i === el)); menu.setAttribute("aria-activedescendant", el.id = "mode-" + el.dataset.value); };
const show = (open) => {
  menu.hidden = !open;
  r.setAttribute("aria-expanded", String(open));
  if (open) { mark(items.find((i) => i.getAttribute("aria-selected") === "true")); menu.focus(); }
};
const pick = (el) => {
  const was = r.dataset.value;
  items.forEach((i) => i.setAttribute("aria-selected", String(i === el)));
  r.dataset.value = el.dataset.value;
  document.getElementById("mode-value").textContent = el.textContent;
  if (was !== el.dataset.value && +f.elements.margin.value === (el.dataset.value === "e" ? 80 : 40)) f.elements.margin.value = el.dataset.value === "e" ? 40 : 80;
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
