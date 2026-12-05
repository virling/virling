const f = document.getElementById("fun"), sum = document.getElementById("fun-sum"), out = document.getElementById("fun-out");
const names = ["Visitors", "Signups or add to carts", "Trials or checkouts", "Paid customers"], short = ["visitors", "signups", "trials", "paid"];
const usd = (n) => "$" + n.toLocaleString("en-US", { minimumFractionDigits: n < 100 ? 2 : 0, maximumFractionDigits: n < 100 ? 2 : 0 });
const pct = (n) => (n * 100).toFixed(2) + "%";
const num = (n) => n.toLocaleString("en-US");
const calc = () => {
  const val = (k) => { const s = f.elements[k].value.trim(); return s === "" ? null : Math.max(0, +s); };
  const steps = names.map((n, i) => ({ i, n: val("s" + i) })).filter((s) => s.n !== null);
  const rev = val("rev"), v = val("s0"), paid = val("s3");
  let drop = null;
  const rows = steps.map((s, k) => {
    const p = k > 0 ? steps[k - 1] : null, r = p && p.n > 0 ? s.n / p.n : null;
    const row = { s, p, r, lost: r === null ? null : 1 - r };
    if (row.lost !== null && (!drop || row.lost > drop.lost)) drop = row;
    return row;
  });
  out.innerHTML = rows.length ? rows.map((x) => {
    const on = x === drop && x.lost > 0;
    return `<tr${on ? ' style="background:var(--revenue-soft)"' : ""}><th scope="row">${names[x.s.i]}${on ? ' <span class="dim">biggest drop</span>' : ""}</th><td>${num(x.s.n)}</td><td>${x.p ? (x.r === null ? "No data" : pct(x.r)) : "Start"}</td><td>${x.lost === null ? (x.p ? "No data" : "") : pct(Math.max(0, x.lost))}</td><td>${v > 0 ? pct(x.s.n / v) : "No data"}</td></tr>`;
  }).join("") : '<tr><td colspan="5">Enter at least one step.</td></tr>';
  sum.innerHTML = [
    ["Visit to paid rate", v > 0 && paid !== null ? pct(paid / v) : "No data"],
    ["Revenue per visitor", v > 0 && rev !== null ? usd(rev / v) : "No data"],
    ["Revenue per customer", paid > 0 && rev !== null ? usd(rev / paid) : "No data"],
    ["Biggest drop", drop && drop.lost > 0 ? `${short[drop.p.i]} to ${short[drop.s.i]}, ${pct(drop.lost)} lost` : "No data"],
  ].map(([k, x]) => `<div><span class="dim">${k}</span><b>${x}</b></div>`).join("");
};
f.addEventListener("input", calc);
f.addEventListener("submit", (e) => e.preventDefault());
calc();
