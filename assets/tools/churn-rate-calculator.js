const f = document.getElementById("churn"), out = document.getElementById("churn-out");
const pct = (n) => (n * 100).toLocaleString("en-US", { maximumFractionDigits: 2 }) + "%";
const months = (n) => (n < 100 ? n.toFixed(1) : Math.round(n).toLocaleString("en-US")) + " months";
const calc = () => {
  const s = +f.start.value, l = +f.lost.value, m = +f.mrr.value, ml = +f.mrrlost.value;
  const c = s > 0 && l <= s ? l / s : NaN, r = m > 0 && ml <= m && f.mrrlost.value !== "" ? ml / m : NaN;
  const rows = [];
  rows.push(["Customer churn rate", c >= 0 ? pct(c) : "No data"]);
  rows.push(["Customer retention rate", c >= 0 ? pct(1 - c) : "No data"]);
  rows.push(["Revenue churn rate", r >= 0 ? pct(r) : "No data"]);
  rows.push(["Implied average lifetime", c > 0 ? months(1 / c) : c === 0 ? "No churn" : "No data"]);
  out.innerHTML = rows.map(([k, x]) => `<div><span class="dim">${k}</span><b>${x}</b></div>`).join("");
};
f.addEventListener("input", calc);
calc();
