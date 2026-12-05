const f = document.getElementById("mer"), out = document.getElementById("mer-out");
const usd = (n) => (n < 0 ? "-$" : "$") + Math.abs(n).toLocaleString("en-US", { minimumFractionDigits: Math.abs(n) < 100 ? 2 : 0, maximumFractionDigits: Math.abs(n) < 100 ? 2 : 0 });
const x = (n) => n.toFixed(2) + "x";
const calc = () => {
  const r = +f.rev.value, c = +f.cost.value, hasM = f.margin.value.trim() !== "", m = Math.min(+f.margin.value, 100) / 100;
  const rows = [];
  rows.push(["MER", c > 0 ? x(r / c) : "No data"]);
  rows.push(["Marketing cost as % of revenue", r > 0 ? (c / r * 100).toFixed(1) + "%" : "No data"]);
  rows.push(["Break-even MER", hasM && m > 0 ? x(1 / m) : hasM ? "Never at 0% margin" : "Add a margin"]);
  if (hasM) {
    const p = r * m - c;
    rows.push([p < 0 ? "Loss after marketing" : "Gross profit after marketing", c > 0 || r > 0 ? usd(p) : "No data"]);
  }
  out.innerHTML = rows.map(([k, v]) => `<div><span class="dim">${k}</span><b>${v}</b></div>`).join("");
};
f.addEventListener("input", calc);
calc();
