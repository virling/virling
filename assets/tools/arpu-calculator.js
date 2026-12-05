const f = document.getElementById("arpu"), body = document.getElementById("arpu-rows"), sum = document.getElementById("arpu-sum");
const r = document.getElementById("r"), menu = document.getElementById("r-menu"), items = [...menu.children];
const usd = (n) => { const a = Math.abs(n), d = a < 100 ? 2 : 0; return (n < 0 ? "-$" : "$") + a.toLocaleString("en-US", { minimumFractionDigits: d, maximumFractionDigits: d }); };
const per = (rev, n) => (n > 0 ? usd(rev / n) : "No data");
[["Organic search", 2000, 70], ["Paid search", 1200, 40], ["Referral", 900, 25], ["Social", 900, 30]].forEach(([name, m, a]) => {
  const tr = document.createElement("tr");
  tr.innerHTML = `<th scope="row">${name}</th><td><input name="m" type="number" min="0" step="0.01" aria-label="${name} revenue" value="${m}"></td><td><input name="a" type="number" min="0" step="1" aria-label="${name} paying accounts" value="${a}"></td><td data-mo></td><td data-yr></td>`;
  tr.dataset.name = name;
  body.appendChild(tr);
});
const total = document.createElement("tr");
body.appendChild(total);
const calc = () => {
  const k = +r.dataset.value, mrr = +f.elements.rev.value / k, acc = +f.elements.acc.value, users = +f.elements.users.value || acc;
  const rows = [...body.rows].slice(0, -1).map((tr) => ({ tr, name: tr.dataset.name, m: +tr.querySelector("[name=m]").value / k, a: +tr.querySelector("[name=a]").value }));
  const t = rows.reduce((s, x) => ({ m: s.m + x.m, a: s.a + x.a }), { m: 0, a: 0 });
  let best = null;
  rows.forEach((x) => { if (x.a > 0 && x.m > 0 && (!best || x.m / x.a > best.m / best.a)) best = x; });
  rows.forEach((x) => {
    x.tr.style.background = x === best ? "var(--revenue-soft)" : "";
    x.tr.querySelector("[data-mo]").innerHTML = per(x.m, x.a) + (x === best ? ' <span class="dim">highest</span>' : "");
    x.tr.querySelector("[data-yr]").textContent = per(x.m * 12, x.a);
  });
  total.innerHTML = `<th scope="row">Sum of channels</th><td><b>${usd(t.m * k)}</b></td><td><b>${t.a.toLocaleString("en-US")}</b></td><td><b>${per(t.m, t.a)}</b></td><td><b>${per(t.m * 12, t.a)}</b></td>`;
  sum.innerHTML = [["ARPU per month", per(mrr, users)], ["ARPU per year", per(mrr * 12, users)], ["ARPA per month", per(mrr, acc)], ["ARPA per year", per(mrr * 12, acc)], ["Users per account", acc > 0 && users > 0 ? (users / acc).toLocaleString("en-US", { maximumFractionDigits: 2 }) : "No data"], ["Highest ARPA channel", best ? best.name : "No data"]].map(([n, x]) => `<div><span class="dim">${n}</span><b>${x}</b></div>`).join("");
};
const mark = (el) => { items.forEach((i) => i.classList.toggle("on", i === el)); menu.setAttribute("aria-activedescendant", el.id = "r-" + el.dataset.value); };
const show = (open) => {
  menu.hidden = !open;
  r.setAttribute("aria-expanded", String(open));
  if (open) { mark(items.find((i) => i.getAttribute("aria-selected") === "true")); menu.focus(); }
};
const pick = (el) => {
  items.forEach((i) => i.setAttribute("aria-selected", String(i === el)));
  r.dataset.value = el.dataset.value;
  document.getElementById("r-value").textContent = el.textContent;
  document.getElementById("rev-label").textContent = document.getElementById("rev-th").textContent = el.dataset.value === "12" ? "ARR ($)" : "MRR ($)";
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
