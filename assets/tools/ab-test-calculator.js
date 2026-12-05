const f = document.getElementById("ab"), rows = document.getElementById("ab-rows"), out = document.getElementById("ab-out"), note = document.getElementById("ab-note");
const usd = (n) => "$" + n.toLocaleString("en-US", { minimumFractionDigits: n < 100 ? 2 : 0, maximumFractionDigits: n < 100 ? 2 : 0 });
const pct = (n) => (n * 100).toFixed(2) + "%";
const sgn = (n) => (n > 0 ? "+" : "") + (n * 100).toFixed(1) + "%";
// Normal CDF via the Abramowitz and Stegun 7.1.26 erf approximation.
const phi = (z) => { const x = Math.abs(z) / Math.SQRT2, t = 1 / (1 + 0.3275911 * x), e = 1 - ((((1.061405429 * t - 1.453152027) * t + 1.421413741) * t - 0.284496736) * t + 0.254829592) * t * Math.exp(-x * x); return z < 0 ? (1 - e) / 2 : (1 + e) / 2; };
const calc = () => {
  const va = +f.va.value, vb = +f.vb.value, ca = Math.min(+f.ca.value, va), cb = Math.min(+f.cb.value, vb);
  const hasR = f.ra.value.trim() !== "" && f.rb.value.trim() !== "", ra = +f.ra.value, rb = +f.rb.value;
  const a = va > 0 ? ca / va : null, b = vb > 0 ? cb / vb : null;
  const cell = (v, c, r) => [v > 0 ? pct(c / v) : "No data", hasR && v > 0 ? usd(r / v) : hasR ? "No data" : "Add revenue", hasR && c > 0 ? usd(r / c) : hasR ? "No data" : "Add revenue"];
  rows.innerHTML = [["A", va, ca, ra], ["B", vb, cb, rb]].map(([k, v, c, r]) => `<tr><th scope="row">${k}</th>${cell(v, c, r).map((s) => `<td>${s}</td>`).join("")}</tr>`).join("");
  const p = va + vb > 0 ? (ca + cb) / (va + vb) : 0, se = va > 0 && vb > 0 ? Math.sqrt(p * (1 - p) * (1 / va + 1 / vb)) : 0;
  const z = se > 0 ? (b - a) / se : null, pv = z === null ? null : 2 * (1 - phi(Math.abs(z)));
  const rpvLift = hasR && va > 0 && vb > 0 && ra > 0 ? (rb / vb) / (ra / va) - 1 : null;
  out.innerHTML = [
    ["Lift in conversion rate", a > 0 && b !== null ? sgn(b / a - 1) : "No data"],
    ["z-score", z === null ? "No data" : z.toFixed(2)],
    ["p-value (two-sided)", pv === null ? "No data" : pv < 0.001 ? "< 0.001" : pv.toFixed(3)],
    ["Confidence", pv === null ? "No data" : ((1 - pv) * 100).toFixed(1) + "%"],
    ["Lift in revenue per visitor", rpvLift === null ? (hasR ? "No data" : "Add revenue") : sgn(rpvLift)],
  ].map(([k, v]) => `<div><span class="dim">${k}</span><b>${v}</b></div>`).join("");
  const msg = [];
  if (pv === null) msg.push("Enter visitors for both variants and at least one conversion to test the difference.");
  else if (pv < 0.05) msg.push(`Significant at 95%: B converts ${b > a ? "better" : "worse"} than A, and a difference this large would happen by chance only ${(pv * 100).toFixed(1)}% of the time if they converted the same.`);
  else msg.push(`Not significant yet: a difference this large would happen by chance ${(pv * 100).toFixed(0)}% of the time even if A and B converted the same. That does not mean they are equal, only that there are not enough visitors yet to tell. Keep the test running to the size you planned rather than stopping early.`);
  if (rpvLift !== null && b !== null && a !== null && b !== a && rpvLift !== 0 && (b > a) !== (rpvLift > 0)) msg.push(`Revenue per visitor points the other way: ${rpvLift > 0 ? "B" : "A"} earns more per visitor, because its buyers spend more per order. Pick the winner on revenue, not orders.`);
  note.textContent = msg.join(" ");
};
f.addEventListener("input", calc);
f.addEventListener("submit", (e) => e.preventDefault());
calc();
