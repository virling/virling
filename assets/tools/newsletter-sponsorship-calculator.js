const f = document.getElementById("nl"), out = document.getElementById("nl-out"), be = document.getElementById("nl-be");
const pct = (n) => (n * 100).toLocaleString("en-US", { maximumFractionDigits: 2 }) + "%";
const usd = (n) => (n < 0 ? "-$" : "$") + Math.abs(n).toLocaleString("en-US", { minimumFractionDigits: 2, maximumFractionDigits: 2 });
const num = (n) => n.toLocaleString("en-US", { maximumFractionDigits: 1 });
const calc = () => {
  const p = +f.price.value, l = +f.list.value, o = +f.open.value / 100, k = +f.click.value / 100, c = +f.conv.value / 100, v = +f.value.value;
  const ok = p >= 0 && l >= 0 && o >= 0 && o <= 1 && k >= 0 && k <= 1 && c >= 0 && c <= 1 && v >= 0;
  const clicks = l * o * k, cust = clicks * c, rev = cust * v;
  const rows = [
    ["Expected clicks", ok ? num(clicks) : "No data"],
    ["Expected customers", ok ? num(cust) : "No data"],
    ["Expected revenue", ok ? usd(rev) : "No data"],
    ["Cost per click", ok && clicks > 0 ? usd(p / clicks) : "No data"],
    ["Cost per customer", ok && cust > 0 ? usd(p / cust) : "No data"],
    ["ROI", ok && p > 0 ? pct((rev - p) / p) : "No data"],
  ];
  out.innerHTML = rows.map(([n, x]) => `<div><span class="dim">${n}</span><b>${x}</b></div>`).join("");
  const need = ok && clicks > 0 && v > 0 ? p / (clicks * v) : NaN;
  be.textContent = !ok || isNaN(need) ? "Enter a list size, open rate, click rate and customer value to see the break-even conversion rate."
    : need > 1 ? `Even if every visitor bought, ${num(clicks)} clicks at ${usd(v)} each would not cover the ${usd(p)} price, so this sponsorship cannot pay back on revenue.`
    : `To break even, ${pct(need)} of the ${num(clicks)} expected visitors need to buy. At your ${pct(c)} conversion rate, this sponsorship ${c >= need ? "pays back" : "does not pay back"} on revenue.`;
};
f.addEventListener("input", calc);
f.addEventListener("submit", (e) => e.preventDefault());
calc();
