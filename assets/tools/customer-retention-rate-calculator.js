const f = document.getElementById("crr"), out = document.getElementById("crr-out"), fx = document.getElementById("crr-formula");
const pct = (n) => (n * 100).toLocaleString("en-US", { maximumFractionDigits: 2 }) + "%";
const num = (n) => n.toLocaleString("en-US");
const calc = () => {
  const s = +f.start.value, e = +f.end.value, n = +f.new.value, kept = e - n;
  const ok = s > 0 && n <= e && kept <= s, r = ok ? kept / s : NaN;
  const rows = [];
  rows.push(["Customer retention rate", ok ? pct(r) : "Check inputs"]);
  rows.push(["Customer churn rate", ok ? pct(1 - r) : "Check inputs"]);
  rows.push(["Existing customers kept", ok ? num(kept) : "Check inputs"]);
  rows.push(["Existing customers lost", ok ? num(s - kept) : "Check inputs"]);
  out.innerHTML = rows.map(([k, x]) => `<div><span class="dim">${k}</span><b>${x}</b></div>`).join("");
  fx.textContent = ok ? `(${num(e)} - ${num(n)}) / ${num(s)} = ${pct(r)}` : "Customers at start must be above 0, new customers at most the end count, and end minus new at most the start count.";
};
f.addEventListener("input", calc);
calc();
