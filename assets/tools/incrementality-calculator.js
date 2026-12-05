const f = document.getElementById("inc"), rows = document.getElementById("inc-rows"), out = document.getElementById("inc-out"), note = document.getElementById("inc-note");
const num = (n, d) => n.toLocaleString("en-US", n !== 0 && Math.abs(n) < 1 ? { maximumSignificantDigits: 2 } : { maximumFractionDigits: d });
const usd = (n) => { const a = Math.abs(n), d = a < 100 ? 2 : 0; return (n < 0 ? "-$" : "$") + a.toLocaleString("en-US", a > 0 && a < 0.01 ? { maximumSignificantDigits: 2 } : { minimumFractionDigits: d, maximumFractionDigits: d }); };
const pct = (n) => (n * 100).toFixed(2) + "%";
// Normal CDF via the Abramowitz and Stegun 7.1.26 erf approximation.
const phi = (z) => { const x = Math.abs(z) / Math.SQRT2, t = 1 / (1 + 0.3275911 * x), e = 1 - ((((1.061405429 * t - 1.453152027) * t + 1.421413741) * t - 0.284496736) * t + 0.254829592) * t * Math.exp(-x * x); return z < 0 ? (1 - e) / 2 : (1 + e) / 2; };
const check = (nt, nc, ct, cc) => {
  const counts = [f.nt, f.nc, f.ct, f.cc];
  if (counts.some((i) => i.value.trim() === "" || !Number.isInteger(+i.value) || +i.value < 0)) return "Enter visitors and customers for both groups as whole numbers of zero or more.";
  if (nt === 0 || nc === 0) return "Both groups need at least one visitor before their rates can be compared.";
  if (ct > nt || cc > nc) return `The ${ct > nt ? "test" : "control"} group has more customers than visitors, so one of those numbers is wrong. Count each customer once.`;
  if (ct + cc === 0) return "Neither group has any customers, so there is nothing to compare yet.";
  if (+f.spend.value < 0 || +f.arpc.value < 0) return "Spend and average revenue per customer cannot be below zero.";
  return "";
};
const calc = () => {
  const nt = +f.nt.value, nc = +f.nc.value, ct = +f.ct.value, cc = +f.cc.value, bad = check(nt, nc, ct, cc);
  if (bad) {
    rows.innerHTML = '<tr><th scope="row">No data</th><td></td><td></td></tr>';
    out.innerHTML = "";
    note.textContent = bad;
    return;
  }
  const hasS = f.spend.value.trim() !== "", hasR = f.arpc.value.trim() !== "", spend = +f.spend.value, arpc = +f.arpc.value;
  const d = ct * nc - cc * nt, inc = d / nc, rev = inc * arpc, p = (ct + cc) / (nt + nc);
  const few = Math.min(p, 1 - p) * Math.min(nt, nc) < 5;
  const z = few ? null : d / nt / nc / Math.sqrt(p * (1 - p) * (1 / nt + 1 / nc)), pv = few ? null : 2 * (1 - phi(Math.abs(z)));
  rows.innerHTML = [["Test", ct, ct / nt], ["Control", cc, cc / nc], ["Expected", (cc * nt) / nc, cc / nc]].map(([k, c, r]) => `<tr><th scope="row">${k}</th><td>${num(c, 1)}</td><td>${pct(r)}</td></tr>`).join("");
  const perSpend = (v) => (!hasS ? "Add spend" : spend === 0 ? "No spend" : d <= 0 ? "No gain" : v());
  out.innerHTML = [
    ["Lift", cc === 0 ? "No baseline" : (d > 0 ? "+" : "") + num((d / (cc * nt)) * 100, 1) + "%"],
    ["Incremental customers", num(inc, 1)],
    ["Incremental revenue", hasR ? usd(rev) : "Add revenue"],
    ["Cost per incremental customer", perSpend(() => usd(spend / inc))],
    ["Incremental ROAS", perSpend(() => (hasR ? num(rev / spend, 2) + "x" : "Add revenue"))],
    ["Larger than chance at 95%?", few ? "Too few" : pv < 0.05 ? "Yes" : "No"],
    ["p-value (two-sided)", few ? "Too few" : pv < 0.0001 ? "Under 0.0001" : pv.toFixed(4)],
  ].map(([k, v]) => `<div><span class="dim">${k}</span><b>${v}</b></div>`).join("");
  const msg = [];
  if (ct === 0) msg.push("The test group has no customers.");
  if (cc === 0) msg.push("The control group has no customers, so lift has no baseline to divide by.");
  if (d < 0) msg.push("Negative lift: the test group bought less often than control, so there is no gain to work out a cost per incremental customer or an incremental ROAS from.");
  if (d === 0) msg.push("Both groups convert at the same rate, so there is no lift and there are no incremental customers.");
  if (hasS && spend === 0) msg.push("With zero spend there is no cost per incremental customer and no incremental ROAS.");
  if (few) msg.push("There are too few customers, or too few visitors who did not buy, for the chance check. Treat the incremental numbers as unproven.");
  else if (pv < 0.05) msg.push("Larger than chance at 95 percent: if the spend changed nothing, a difference this large in either direction would turn up less than 5% of the time.");
  else if (d !== 0) msg.push(`Not larger than chance at 95 percent: a difference this large would turn up about ${(pv * 100).toFixed(1)}% of the time even if the spend changed nothing. The incremental numbers could be zero, so plan a larger test before acting on them.`);
  note.textContent = msg.join(" ");
};
f.addEventListener("input", calc);
f.addEventListener("submit", (e) => e.preventDefault());
calc();
