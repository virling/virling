const f = document.getElementById("gm"), out = document.getElementById("gm-out");
const usd = (n) => (n < 0 ? "-$" : "$") + Math.abs(n).toLocaleString("en-US", { minimumFractionDigits: 2, maximumFractionDigits: 2 });
const calc = () => {
  const n = (k) => Math.max(+f.elements[k].value || 0, 0);
  const rev = n("rev"), cost = n("cogs") + n("fees") + n("ship"), gp = rev - cost;
  const pct = (x, d) => (rev > 0 && d > 0 ? +(x / d * 100).toFixed(1) + "%" : "No data");
  const rows = [["Gross profit", rev > 0 ? usd(gp) : "No data"], ["Gross margin", pct(gp, rev)], ["Markup", pct(gp, cost)], ["Cost of sales", rev > 0 ? usd(cost) : "No data"]];
  out.innerHTML = rows.map(([k, x]) => `<div><span class="dim">${k}</span><b>${x}</b></div>`).join("");
};
f.addEventListener("input", calc);
f.addEventListener("submit", (e) => e.preventDefault());
calc();
