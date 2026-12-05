const f = document.getElementById("aov"), body = document.getElementById("aov-rows"), sum = document.getElementById("aov-sum");
const usd = (n) => "$" + n.toLocaleString("en-US", { minimumFractionDigits: 2, maximumFractionDigits: 2 });
const aov = (x) => (x.o > 0 ? usd(x.r / x.o) : "No data");
[["Organic search", 12000, 200], ["Paid social", 6000, 150], ["Email", 7500, 100], ["Referral", 3000, 30], ["Other", 1500, 20]].forEach(([name, r, o]) => {
  const tr = document.createElement("tr");
  tr.innerHTML = `<th scope="row">${name}</th><td><input name="r" type="number" min="0" step="0.01" aria-label="${name} revenue" value="${r}"></td><td><input name="o" type="number" min="0" step="1" aria-label="${name} orders" value="${o}"></td><td data-out></td>`;
  tr.dataset.name = name;
  body.appendChild(tr);
});
const total = document.createElement("tr");
body.appendChild(total);
const calc = () => {
  const rows = [...body.rows].slice(0, -1).map((tr) => ({ tr, name: tr.dataset.name, r: +tr.querySelector("[name=r]").value, o: +tr.querySelector("[name=o]").value }));
  const t = rows.reduce((a, x) => ({ r: a.r + x.r, o: a.o + x.o }), { r: 0, o: 0 });
  let best = null;
  rows.forEach((x) => { if (x.o > 0 && x.r > 0 && (!best || x.r / x.o > best.r / best.o)) best = x; });
  rows.forEach((x) => {
    x.tr.style.background = x === best ? "var(--revenue-soft)" : "";
    x.tr.querySelector("[data-out]").innerHTML = aov(x) + (x === best ? ' <span class="dim">highest</span>' : "");
  });
  total.innerHTML = `<th scope="row">Sum of channels</th><td><b>${usd(t.r)}</b></td><td><b>${t.o.toLocaleString("en-US")}</b></td><td><b>${aov(t)}</b></td>`;
  const all = { r: +f.elements.rev.value, o: +f.elements.orders.value };
  const overall = all.o > 0 ? all : t;
  sum.innerHTML = [["Average order value", aov(overall)], ["Highest AOV channel", best ? best.name : "No data"], ["Its average order", best ? aov(best) : "No data"]].map(([k, x]) => `<div><span class="dim">${k}</span><b>${x}</b></div>`).join("");
};
f.addEventListener("input", calc);
f.addEventListener("submit", (e) => e.preventDefault());
calc();
