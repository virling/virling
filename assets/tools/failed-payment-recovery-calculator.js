const f = document.getElementById("fpr"), out = document.getElementById("fpr-out"), fx = document.getElementById("fpr-formula");
const pct = (n) => (n * 100).toLocaleString("en-US", { maximumFractionDigits: 2 }) + "%";
const usd = (n) => { const a = Math.abs(n), d = a < 100 ? 2 : 0; return (n < 0 ? "-$" : "$") + a.toLocaleString("en-US", { minimumFractionDigits: d, maximumFractionDigits: d }); };
const share = (el) => (el.value !== "" && +el.value >= 0 && +el.value <= 100 ? +el.value / 100 : NaN);
const calc = () => {
  const m = +f.mrr.value, fail = share(f.fail), now = share(f.now), better = share(f.better);
  const ok = m > 0 && fail >= 0 && now >= 0, risk = m * fail, lost = risk * (1 - now);
  const okb = ok && better >= 0, lostb = risk * (1 - better), saved = lost - lostb;
  const rows = [["MRR at risk per month", ok ? usd(risk) : "No data"], ["MRR lost per month", ok ? usd(lost) : "No data"], ["MRR lost per year", ok ? usd(lost * 12) : "No data"], ["MRR saved per month", okb ? usd(saved) : "No data"], ["MRR saved per year", okb ? usd(saved * 12) : "No data"]];
  out.innerHTML = rows.map(([k, x]) => `<div><span class="dim">${k}</span><b>${x}</b></div>`).join("");
  fx.innerHTML = ok ? `<code>${usd(m)} &times; ${pct(fail)} &times; (1 - ${pct(now)}) = ${usd(lost)}</code> lost each month today` + (okb ? `, <code>${usd(lostb)}</code> after improvements.` : ".") : "Enter an MRR above zero and shares between 0 and 100.";
};
f.addEventListener("input", calc);
f.addEventListener("submit", (e) => e.preventDefault());
calc();
