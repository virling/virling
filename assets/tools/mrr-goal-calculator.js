const f = document.getElementById("goal"), out = document.getElementById("goal-out"), how = document.getElementById("goal-how");
const usd = (n) => { const d = n < 100 ? 2 : 0; return "$" + n.toLocaleString("en-US", { minimumFractionDigits: d, maximumFractionDigits: d }); };
const num = (n) => n.toLocaleString("en-US");
const pct = (n) => +n.toFixed(2) + "%";
const up = (n) => Math.ceil(n - 1e-9);
const calc = () => {
  const v = (n) => Math.max(+f.elements[n].value, 0);
  const t = v("target"), p = v("price"), y = v("yearly"), s = Math.min(v("share"), 100) / 100, c = Math.min(v("churn"), 100) / 100, cv = Math.min(v("conv"), 100) / 100;
  const arpu = p * (1 - s) + (y / 12) * s, ok = arpu > 0 && t > 0;
  const n = ok ? up(t / arpu) : 0, nw = up(n * c), vis = cv > 0 ? up(nw / cv) : 0;
  out.innerHTML = [["Paying customers needed", ok ? num(n) : "No data"], ["New customers per month to hold it", ok ? num(nw) : "No data"], ["Visitors per month", ok && cv > 0 ? num(vis) : "No data"], ["Average MRR per customer", arpu > 0 ? usd(arpu) : "No data"]].map(([k, x]) => `<div><span class="dim">${k}</span><b>${x}</b></div>`).join("");
  how.textContent = ok ? `${usd(t)} / ${usd(arpu)} per customer = ${num(n)} customers. ${num(n)} × ${pct(c * 100)} churn = ${num(nw)} new a month.` + (cv > 0 ? ` ${num(nw)} / ${pct(cv * 100)} conversion = ${num(vis)} visitors a month.` : "") : "Enter a target MRR and a price above 0.";
};
f.addEventListener("input", calc);
f.addEventListener("submit", (e) => e.preventDefault());
calc();
