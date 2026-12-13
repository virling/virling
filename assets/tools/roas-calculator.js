const f = document.getElementById("roas"), out = document.getElementById("roas-out");
const usd = (n) => (n < 0 ? "-$" : "$") + Math.abs(n).toLocaleString("en-US", { minimumFractionDigits: Math.abs(n) < 100 ? 2 : 0, maximumFractionDigits: Math.abs(n) < 100 ? 2 : 0 });
const x = (n) => n.toFixed(2) + "x (" + Math.round(n * 100).toLocaleString("en-US") + "%)";
const calc = () => {
  const s = +f.spend.value, r = +f.rev.value, hasM = f.margin.value.trim() !== "", m = Math.min(+f.margin.value, 100) / 100;
  const rows = [];
  rows.push(["ROAS", s > 0 ? x(r / s) : "No data"]);
  rows.push(["Break-even ROAS", hasM && m > 0 ? x(1 / m) : hasM ? "Never at 0% margin" : "Add a margin"]);
  if (hasM) {
    const p = r * m - s;
    rows.push([p < 0 ? "Loss after ad spend" : "Profit after ad spend", s > 0 || r > 0 ? usd(p) : "No data"]);
  } else {
    rows.push(["Revenue minus ad spend", s > 0 || r > 0 ? usd(r - s) : "No data"]);
  }
  out.innerHTML = rows.map(([k, v]) => `<div><span class="dim">${k}</span><b${k.startsWith("Profit") ? ' class="money"' : ""}>${v}</b></div>`).join("");
};
f.addEventListener("input", calc);
calc();
