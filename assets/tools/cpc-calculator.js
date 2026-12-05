const f = document.getElementById("cpc"), out = document.getElementById("cpc-out");
const pct = (n) => (n * 100).toLocaleString("en-US", { maximumFractionDigits: 2 }) + "%";
const usd = (n) => (n < 0 ? "-$" : "$") + Math.abs(n).toLocaleString("en-US", { minimumFractionDigits: 2, maximumFractionDigits: 2 });
const calc = () => {
  const s = +f.spend.value, k = +f.clicks.value, c = +f.cust.value, r = +f.rev.value;
  const hasC = f.cust.value.trim() !== "" && c >= 0, hasR = f.rev.value.trim() !== "" && r >= 0, hasM = f.margin.value.trim() !== "";
  const m = Math.min(Math.max(+f.margin.value, 0), 100) / 100;
  const rows = [];
  rows.push(["CPC", s >= 0 && k > 0 ? usd(s / k) : "No data"]);
  rows.push(["Clicks that became customers", hasC && k > 0 && c <= k ? pct(c / k) : "Add customers"]);
  rows.push(["Cost per customer", hasC && c > 0 && s >= 0 ? usd(s / c) : "Add customers"]);
  rows.push(["Revenue per click", hasR && k > 0 ? usd(r / k) : "Add revenue"]);
  rows.push([hasM ? "Break-even CPC" : "Break-even CPC (on revenue)", hasR && k > 0 ? usd(r / k * (hasM ? m : 1)) : "Add revenue"]);
  out.innerHTML = rows.map(([n, x]) => `<div><span class="dim">${n}</span><b>${x}</b></div>`).join("");
};
f.addEventListener("input", calc);
f.addEventListener("submit", (e) => e.preventDefault());
calc();
