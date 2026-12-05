const f = document.getElementById("grow"), out = document.getElementById("grow-out"), fx = document.getElementById("grow-fx");
const pct = (n) => (n * 100).toLocaleString("en-US", { maximumFractionDigits: 2 }) + "%";
const calc = () => {
  const s = +f.elements.start.value, e = +f.elements.end.value, n = +f.elements.n.value;
  const ok = s > 0 && e >= 0 && n > 0;
  const g = e / s - 1, m = Math.pow(e / s, 1 / n) - 1, y = Math.pow(1 + m, 12) - 1;
  out.innerHTML = [["Total growth", ok ? pct(g) : "No data"], ["Compound monthly growth (CMGR)", ok ? pct(m) : "No data"], ["Annualized growth", ok ? pct(y) : "No data"]].map(([k, x]) => `<div><span class="dim">${k}</span><b>${x}</b></div>`).join("");
  fx.textContent = ok ? `Simple average: ${pct(g / n)} a month. Compounding at ${pct(m)} a month for ${n} months gives the same ${pct(g)} total.` : "Enter a starting revenue above zero, an ending revenue of zero or more, and at least 1 month.";
};
f.addEventListener("input", calc);
f.addEventListener("submit", (e) => e.preventDefault());
calc();
