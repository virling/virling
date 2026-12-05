const f = document.getElementById("cpm"), out = document.getElementById("cpm-out");
const pct = (n) => (n * 100).toLocaleString("en-US", { maximumFractionDigits: 2 }) + "%";
const usd = (n) => (n < 0 ? "-$" : "$") + Math.abs(n).toLocaleString("en-US", { minimumFractionDigits: 2, maximumFractionDigits: 2 });
const calc = () => {
  const c = +f.cost.value, i = +f.imps.value, k = +f.clicks.value, r = +f.rev.value, has = f.rev.value !== "" && r >= 0;
  const rows = [];
  rows.push(["CPM", c >= 0 && i > 0 ? usd(c / i * 1000) : "No data"]);
  rows.push(["CPC", c >= 0 && k > 0 ? usd(c / k) : "No data"]);
  rows.push(["CTR", i > 0 && k >= 0 && k <= i ? pct(k / i) : "No data"]);
  rows.push(["Revenue per thousand impressions", has && i > 0 ? usd(r / i * 1000) : "Add revenue"]);
  rows.push(["Return on the placement", has && c > 0 ? pct((r - c) / c) : "Add revenue"]);
  out.innerHTML = rows.map(([n, x]) => `<div><span class="dim">${n}</span><b>${x}</b></div>`).join("");
};
f.addEventListener("input", calc);
f.addEventListener("submit", (e) => e.preventDefault());
calc();
