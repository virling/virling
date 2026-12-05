const f = document.getElementById("raise"), out = document.getElementById("raise-out");
const pct = (n) => (n * 100).toLocaleString("en-US", { maximumFractionDigits: 2 }) + "%";
const usd = (n) => (n < 0 ? "-$" : "$") + Math.abs(n).toLocaleString("en-US", { minimumFractionDigits: 2, maximumFractionDigits: 2 });
const num = (n) => n.toLocaleString("en-US", { maximumFractionDigits: 1 });
const calc = () => {
  const p0 = +f.old.value, p1 = +f.new.value, n = +f.subs.value, l = +f.lose.value / 100;
  const ok = p0 > 0 && p1 > 0 && n > 0, lok = ok && f.lose.value !== "" && l >= 0 && l <= 1;
  const before = p0 * n, after = p1 * n * (1 - l), be = 1 - p0 / p1;
  const rows = [];
  rows.push(["Monthly revenue before", ok ? usd(before) : "No data"]);
  rows.push(["New monthly revenue", lok ? usd(after) : "No data"]);
  rows.push(["Change in monthly revenue", lok ? usd(after - before) + " (" + (after >= before ? "+" : "") + pct(after / before - 1) + ")" : "No data"]);
  rows.push(["Break-even churn", !ok ? "No data" : be >= 0 ? pct(be) : "None, price is lower"]);
  rows.push([be >= 0 ? "Customers you can lose" : "Customers needed to break even", !ok ? "No data" : be >= 0 ? num(n * be) : num(n * p0 / p1)]);
  out.innerHTML = rows.map(([k, x]) => `<div><span class="dim">${k}</span><b>${x}</b></div>`).join("");
};
f.addEventListener("input", calc);
f.addEventListener("submit", (e) => e.preventDefault());
calc();
