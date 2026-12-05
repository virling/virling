const f = document.getElementById("pc"), out = document.getElementById("pc-out"), be = document.getElementById("pc-be");
const pct = (n) => (n * 100).toLocaleString("en-US", { maximumFractionDigits: 2 }) + "%";
const usd = (n) => (n < 0 ? "-$" : "$") + Math.abs(n).toLocaleString("en-US", { minimumFractionDigits: 2, maximumFractionDigits: 2 });
const num = (n) => n.toLocaleString("en-US", { maximumFractionDigits: 1 });
const calc = () => {
  const p = +f.price.value, d = +f.dl.value, e = +f.eps.value, r = +f.visit.value / 100, c = +f.conv.value / 100, v = +f.value.value;
  const ok = p >= 0 && d >= 0 && e >= 0 && r >= 0 && r <= 1 && c >= 0 && c <= 1 && v >= 0;
  const dls = d * e, visits = dls * r, cust = visits * c, rev = cust * v;
  const rows = [
    ["CPM", ok && dls > 0 ? usd(p / dls * 1000) : "No data"],
    ["Expected visits", ok ? num(visits) : "No data"],
    ["Cost per visit", ok && visits > 0 ? usd(p / visits) : "No data"],
    ["Expected customers", ok ? num(cust) : "No data"],
    ["Expected revenue", ok ? usd(rev) : "No data"],
    ["ROI", ok && p > 0 ? pct((rev - p) / p) : "No data"],
  ];
  out.innerHTML = rows.map(([n, x]) => `<div><span class="dim">${n}</span><b>${x}</b></div>`).join("");
  const need = ok && visits > 0 && v > 0 ? p / (visits * v) : NaN;
  be.textContent = !ok || isNaN(need) ? "Enter downloads, episodes, a visit rate and customer value to see the break-even conversion rate."
    : need > 1 ? `Even if every visitor bought, ${num(visits)} visits at ${usd(v)} each would not cover the ${usd(p)} price, so this sponsorship cannot pay back on revenue.`
    : `To break even, ${pct(need)} of the ${num(visits)} expected visitors need to buy. At your ${pct(c)} conversion rate, this sponsorship ${c >= need ? "pays back" : "does not pay back"} on revenue.`;
};
f.addEventListener("input", calc);
f.addEventListener("submit", (e) => e.preventDefault());
calc();
