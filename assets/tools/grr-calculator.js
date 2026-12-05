const f = document.getElementById("grr"), out = document.getElementById("grr-out"), fx = document.getElementById("grr-formula");
const pct = (n) => (n * 100).toLocaleString("en-US", { maximumFractionDigits: 2 }) + "%";
const usd = (n) => { const a = Math.abs(n), d = a < 100 ? 2 : 0; return (n < 0 ? "-$" : "$") + a.toLocaleString("en-US", { minimumFractionDigits: d, maximumFractionDigits: d }); };
const calc = () => {
  const s = +f.start.value, l = +f.churn.value, c = +f.con.value;
  const ok = s > 0 && l >= 0 && c >= 0 && c + l <= s, kept = s - l - c;
  const rows = [["Gross revenue retention", ok ? pct(kept / s) : "No data"], ["MRR kept", ok ? usd(kept) : "No data"], ["MRR lost", ok ? usd(l + c) : "No data"]];
  out.innerHTML = rows.map(([k, x]) => `<div><span class="dim">${k}</span><b>${x}</b></div>`).join("");
  fx.innerHTML = ok ? `GRR is the starting MRR minus churned MRR minus contraction MRR, divided by the starting MRR: <code>(${usd(s)} - ${usd(l)} - ${usd(c)}) / ${usd(s)} = ${pct(kept / s)}</code>` : "Enter a starting MRR above zero, with churned and contraction MRR no larger than it.";
};
f.addEventListener("input", calc);
f.addEventListener("submit", (e) => e.preventDefault());
calc();
