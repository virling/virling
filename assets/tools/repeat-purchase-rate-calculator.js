const f = document.getElementById("rp"), body = document.getElementById("rp-rows"), sum = document.getElementById("rp-sum");
const d = document.getElementById("d"), menu = document.getElementById("d-menu"), items = [...menu.children];
const pct = (a, b) => (b > 0 ? (a / b * 100).toLocaleString("en-US", { maximumFractionDigits: 1 }) + "%" : "No data");
const num = (n) => n.toLocaleString("en-US", { maximumFractionDigits: 2 });
[["Organic search", 400, 100], ["Paid social", 300, 45], ["Email", 150, 60], ["Referral", 100, 30], ["Other", 50, 15]].forEach(([name, c, r]) => {
  const tr = document.createElement("tr");
  tr.innerHTML = `<th scope="row">${name}</th><td><input name="c" type="number" min="0" step="1" aria-label="${name} customers" value="${c}"></td><td><input name="r" type="number" min="0" step="1" aria-label="${name} customers with 2 or more orders" value="${r}"></td><td data-out></td>`;
  tr.dataset.name = name;
  body.appendChild(tr);
});
const total = document.createElement("tr");
body.appendChild(total);
const calc = () => {
  const rows = [...body.rows].slice(0, -1).map((tr) => ({ tr, name: tr.dataset.name, c: +tr.querySelector("[name=c]").value, r: +tr.querySelector("[name=r]").value }));
  const t = rows.reduce((a, x) => ({ c: a.c + x.c, r: a.r + x.r }), { c: 0, r: 0 });
  let best = null;
  rows.forEach((x) => { if (x.c > 0 && x.r > 0 && (!best || x.r / x.c > best.r / best.c)) best = x; });
  rows.forEach((x) => {
    x.tr.style.background = x === best ? "var(--revenue-soft)" : "";
    x.tr.querySelector("[data-out]").innerHTML = pct(x.r, x.c) + (x === best ? ' <span class="dim">highest</span>' : "");
  });
  total.innerHTML = `<th scope="row">Sum of channels</th><td><b>${t.c.toLocaleString("en-US")}</b></td><td><b>${t.r.toLocaleString("en-US")}</b></td><td><b>${pct(t.r, t.c)}</b></td>`;
  const cust = +f.elements.cust.value, rep = +f.elements.rep.value, orders = +f.elements.orders.value, days = +d.dataset.value;
  const freq = cust > 0 && orders > 0 ? orders / cust : 0;
  sum.innerHTML = [["Repeat purchase rate", pct(rep, cust)], ["Purchase frequency", freq ? num(freq) + " orders" : "No data"], ["Average days between orders", freq ? Math.round(days / freq).toLocaleString("en-US") + " days" : "No data"], ["Best first channel", best ? best.name : "No data"]].map(([k, x]) => `<div><span class="dim">${k}</span><b>${x}</b></div>`).join("");
};
const mark = (el) => { items.forEach((i) => i.classList.toggle("on", i === el)); menu.setAttribute("aria-activedescendant", el.id = "d-" + el.dataset.value); };
const show = (open) => {
  menu.hidden = !open;
  d.setAttribute("aria-expanded", String(open));
  if (open) { mark(items.find((i) => i.getAttribute("aria-selected") === "true")); menu.focus(); }
};
const pick = (el) => {
  items.forEach((i) => i.setAttribute("aria-selected", String(i === el)));
  d.dataset.value = el.dataset.value;
  document.getElementById("d-value").textContent = el.textContent;
  show(false);
  d.focus();
  calc();
};
d.addEventListener("click", () => show(menu.hidden));
d.addEventListener("keydown", (e) => { if (e.key === "ArrowDown" || e.key === "ArrowUp") { e.preventDefault(); show(true); } });
items.forEach((i) => { i.addEventListener("click", () => pick(i)); i.addEventListener("mousemove", () => mark(i)); });
menu.addEventListener("keydown", (e) => {
  const at = items.findIndex((i) => i.classList.contains("on"));
  if (e.key === "ArrowDown" || e.key === "ArrowUp") { e.preventDefault(); mark(items[(at + (e.key === "ArrowDown" ? 1 : items.length - 1)) % items.length]); }
  else if (e.key === "Enter" || e.key === " ") { e.preventDefault(); pick(items[at]); }
  else if (e.key === "Escape" || e.key === "Tab") { show(false); d.focus(); }
});
document.addEventListener("click", (e) => { if (!menu.hidden && !e.target.closest(".tool-pick")) show(false); });
f.addEventListener("input", calc);
f.addEventListener("submit", (e) => e.preventDefault());
calc();
