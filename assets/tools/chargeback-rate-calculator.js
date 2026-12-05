const f = document.getElementById("cb"), out = document.getElementById("cb-out");
const pct = (n) => (n * 100).toLocaleString("en-US", { maximumFractionDigits: 2 }) + "%";
const usd = (n) => "$" + n.toLocaleString("en-US", { minimumFractionDigits: 2, maximumFractionDigits: 2 });
const num = (n) => n.toLocaleString("en-US", { maximumFractionDigits: 0 });
const calc = () => {
  const t = +f.tx.value, n = +f.cb.value, a = +f.aov.value || 0, d = +f.fee.value || 0;
  const r = t > 0 && n >= 0 && n <= t ? n / t : NaN, ok = r >= 0;
  const gap = (x) => {
    if (!ok) return "No data";
    const p = Math.abs(x - r) * 100, p2 = p.toLocaleString("en-US", { maximumFractionDigits: 2 });
    if (r >= x) return p2 + " points over";
    const left = Math.ceil(t * x - 1e-9) - n;
    return p2 + " points under (" + num(left) + " more " + (left === 1 ? "chargeback" : "chargebacks") + ")";
  };
  const tier = !ok ? "No data" : r >= 0.03 && n >= 300 ? "HECM" : r >= 0.015 && n >= 100 ? "ECM" : "Not in the program";
  const rows = [];
  rows.push(["Chargeback rate", ok ? pct(r) : "No data"]);
  rows.push(["Monthly chargeback cost", ok && (a > 0 || d > 0) ? usd(n * (a + d)) : "Add order value or fee"]);
  rows.push(["To 0.5% (Visa VAMP non-compliant)", gap(0.005)]);
  rows.push(["To 1.5% (Mastercard ECM, Visa VAMP excessive)", gap(0.015)]);
  rows.push(["To 3% (Mastercard HECM)", gap(0.03)]);
  rows.push(["Mastercard level, rate and count", tier]);
  out.innerHTML = rows.map(([k, x]) => `<div><span class="dim">${k}</span><b>${x}</b></div>`).join("");
};
f.addEventListener("input", calc);
f.addEventListener("submit", (e) => e.preventDefault());
calc();
