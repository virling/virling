const f = document.getElementById("iroi"), out = document.getElementById("iroi-out");
const usd = (n) => (n < 0 ? "-$" : "$") + Math.abs(n).toLocaleString("en-US", { minimumFractionDigits: Math.abs(n) < 100 ? 2 : 0, maximumFractionDigits: Math.abs(n) < 100 ? 2 : 0 });
const pct = (n) => (n * 100).toLocaleString("en-US", { maximumFractionDigits: n !== 0 && Math.abs(n) < 0.1 ? 2 : 0 }) + "%";
const calc = () => {
  const cost = +f.fee.value + +f.product.value, v = +f.visits.value, cr = Math.min(+f.cr.value, 100) / 100, aov = +f.aov.value;
  const rev = v * cr * aov, be = cost / (v * aov);
  const rows = [];
  rows.push(["ROI", cost > 0 ? pct((rev - cost) / cost) : "Add a cost"]);
  rows.push(["Revenue per post", usd(rev)]);
  rows.push(["Break-even conversion rate", v > 0 && aov > 0 ? (be > 1 ? "Above 100%" : pct(be)) : "Add visits and order value"]);
  out.innerHTML = rows.map(([k, val]) => `<div><span class="dim">${k}</span><b>${val}</b></div>`).join("");
};
f.addEventListener("input", calc);
calc();
