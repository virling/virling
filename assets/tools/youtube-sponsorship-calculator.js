const f = document.getElementById("yc"), out = document.getElementById("yc-out"), be = document.getElementById("yc-be");
const pct = (n) => (n * 100).toLocaleString("en-US", { maximumFractionDigits: 2 }) + "%";
const usd = (n) => (n < 0 ? "-$" : "$") + Math.abs(n).toLocaleString("en-US", { minimumFractionDigits: 2, maximumFractionDigits: 2 });
const num = (n) => n.toLocaleString("en-US", { maximumFractionDigits: 1 });
const calc = () => {
  const p = +f.price.value, w = +f.views.value, r = +f.ctr.value / 100, c = +f.conv.value / 100, v = +f.value.value;
  const ok = p >= 0 && w >= 0 && r >= 0 && r <= 1 && c >= 0 && c <= 1 && v >= 0;
  const clicks = w * r, cust = clicks * c, rev = cust * v;
  const rows = [
    ["Effective CPM", ok && w > 0 ? usd(p / w * 1000) : "No data"],
    ["Expected clicks", ok ? num(clicks) : "No data"],
    ["Cost per click", ok && clicks > 0 ? usd(p / clicks) : "No data"],
    ["Expected customers", ok ? num(cust) : "No data"],
    ["Expected revenue", ok ? usd(rev) : "No data"],
    ["ROI", ok && p > 0 ? pct((rev - p) / p) : "No data"],
  ];
  out.innerHTML = rows.map(([n, x]) => `<div><span class="dim">${n}</span><b>${x}</b></div>`).join("");
  const need = ok && clicks > 0 && v > 0 ? p / (clicks * v) : NaN;
  be.textContent = !ok || isNaN(need) ? "Enter views, a click-through rate and revenue per customer to see the break-even conversion rate."
    : need > 1 ? `Even if every click bought, ${num(clicks)} clicks at ${usd(v)} each would not cover the ${usd(p)} price, so this sponsorship cannot pay back on revenue.`
    : `To break even, ${pct(need)} of the ${num(clicks)} expected clicks need to buy. At your ${pct(c)} conversion rate, this sponsorship ${c >= need ? "pays back" : "does not pay back"} on revenue.`;
};
f.addEventListener("input", calc);
f.addEventListener("submit", (e) => e.preventDefault());
calc();
