const f = document.getElementById("nrr"), out = document.getElementById("nrr-out"), fx = document.getElementById("nrr-formula");
const pct = (n) => (n * 100).toLocaleString("en-US", { maximumFractionDigits: 2 }) + "%";
const usd = (n) => { const a = Math.abs(n), d = a < 100 ? 2 : 0; return (n < 0 ? "-$" : "$") + a.toLocaleString("en-US", { minimumFractionDigits: d, maximumFractionDigits: d }); };
const calc = () => {
  const s = +f.start.value, e = +f.exp.value, c = +f.con.value, l = +f.churn.value;
  const ok = s > 0 && e >= 0 && c >= 0 && l >= 0 && c + l <= s;
  const end = s + e - c - l, kept = s - c - l;
  const rows = [["Net revenue retention", ok ? pct(end / s) : "No data"], ["Gross revenue retention", ok ? pct(kept / s) : "No data"], ["MRR at end of period", ok ? usd(end) : "No data"]];
  out.innerHTML = rows.map(([k, x]) => `<div><span class="dim">${k}</span><b>${x}</b></div>`).join("");
  fx.innerHTML = ok ? `<code>NRR = (${usd(s)} + ${usd(e)} - ${usd(c)} - ${usd(l)}) / ${usd(s)} = ${pct(end / s)}</code><br><code>GRR = (${usd(s)} - ${usd(c)} - ${usd(l)}) / ${usd(s)} = ${pct(kept / s)}</code>` : "Enter a starting MRR above zero, with contraction and churned MRR no larger than it.";
};
f.addEventListener("input", calc);
calc();
