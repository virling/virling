const f = document.getElementById("roi"), out = document.getElementById("roi-out");
const usd = (n) => "$" + n.toLocaleString("en-US", { minimumFractionDigits: n < 100 ? 2 : 0, maximumFractionDigits: n < 100 ? 2 : 0 });
const calc = () => {
  const v = +f.visitors.value, r = +f.revenue.value, s = +f.spend.value, a = +f.avg.value;
  const rows = [];
  rows.push(["Revenue per visitor", v > 0 ? usd(r / v) : "No data"]);
  rows.push(["Return on spend", s > 0 ? (r / s).toFixed(1) + "x" : "No data"]);
  rows.push(["Profit", s > 0 || r > 0 ? usd(r - s) : "No data"]);
  rows.push(["Break-even revenue per visitor", v > 0 && s > 0 ? usd(s / v) : "No data"]);
  if (a > 0 && v > 0) rows.push(["Against your site average", (r / v / a).toFixed(1) + "x"]);
  out.innerHTML = rows.map(([k, x]) => `<div><span class="dim">${k}</span><b>${x}</b></div>`).join("");
};
f.addEventListener("input", calc);
calc();
