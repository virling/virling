const f = document.getElementById("cac"), out = document.getElementById("cac-out");
const usd = (n) => "$" + n.toLocaleString("en-US", { minimumFractionDigits: n < 100 ? 2 : 0, maximumFractionDigits: n < 100 ? 2 : 0 });
const months = (n) => (n < 10 ? n.toFixed(1) : Math.round(n).toLocaleString("en-US")) + " months";
const calc = () => {
  const c = +f.cac.value, r = +f.mrr.value, m = Math.min(+f.margin.value, 100) / 100;
  const g = r * m;
  const rows = [];
  rows.push(["CAC payback", c > 0 && g > 0 ? months(c / g) : "No data"]);
  rows.push(["Monthly gross profit per customer", r > 0 && m > 0 ? usd(g) : "No data"]);
  rows.push(["Payback without margin", c > 0 && r > 0 ? months(c / r) : "No data"]);
  rows.push(["Gross profit in the first year", g > 0 ? usd(g * 12) : "No data"]);
  out.innerHTML = rows.map(([k, x]) => `<div><span class="dim">${k}</span><b>${x}</b></div>`).join("");
};
f.addEventListener("input", calc);
calc();
