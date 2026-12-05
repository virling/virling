const f = document.getElementById("acv"), out = document.getElementById("acv-out"), how = document.getElementById("acv-how");
const g = document.getElementById("avg"), avgOut = document.getElementById("avg-out"), avgHow = document.getElementById("avg-how");
const usd = (n) => { const d = n < 100 ? 2 : 0; return "$" + n.toLocaleString("en-US", { minimumFractionDigits: d, maximumFractionDigits: d }); };
const stats = (rows) => rows.map(([k, x]) => `<div><span class="dim">${k}</span><b>${x}</b></div>`).join("");
const max = 1e12;
const check = (value, term, fees) => !(value > 0 && value <= max) ? "Enter a contract value above 0, up to 1 trillion."
  : !(term >= 1 && term <= 120) ? "Enter a term from 1 to 120 months."
  : !(fees >= 0 && fees <= max) ? "Enter one-time fees from 0 to 1 trillion, or leave them empty." : "";
const calc = () => {
  const e = f.elements, value = e.value.valueAsNumber, term = e.term.valueAsNumber;
  const fees = e.fees.value === "" && !e.fees.validity.badInput ? 0 : e.fees.valueAsNumber;
  const err = check(value, term, fees);
  out.innerHTML = err ? "" : stats([["Annual contract value", usd(value / term * 12)], ["Total contract value", usd(value + fees)], ["Monthly equivalent", usd(value / term)]]);
  how.textContent = err || `ACV is ${usd(value)} / ${term} months times 12. TCV is ${usd(value)} plus ${usd(fees)} of one-time fees.` + (term < 12 ? " The term is shorter than a year, so ACV assumes it renews at the same price." : "");
};
const num = (s) => /^\$?(\d+|\d{1,3}(,\d{3})+)(\.\d+)?$/.test(s) ? Number(s.replace(/[$,]/g, "")) : NaN;
const avg = () => {
  const ok = [], bad = [];
  g.elements.lines.value.split(/\r?\n/).forEach((line, i) => {
    if (!line.trim()) return;
    // A comma right before exactly three digits is a thousands separator, unless the value has none.
    const c = line.split(/^\s*\$?\d{4,}[^\s;]*\s*$/.test(line) ? "," : /[\t;]|,(?!\d{3}(?!\d))/).map((s) => s.trim());
    while (c.length > 2 && !c[c.length - 1]) c.pop();
    const v = c.map(num);
    if (v.length < 2 || v.length > 3 || check(v[0], v[1], v.length > 2 ? v[2] : 0)) bad.push(i + 1);
    else ok.push({ acv: v[0] / v[1] * 12, tcv: v[0] + (v[2] || 0) });
  });
  const n = ok.length, sum = (k) => ok.reduce((s, x) => s + x[k], 0);
  avgOut.innerHTML = n ? stats([["Average ACV", usd(sum("acv") / n)], ["Total ACV", usd(sum("acv"))], ["Average TCV", usd(sum("tcv") / n)], ["Contracts counted", n.toLocaleString("en-US")]]) : "";
  const skip = bad.length ? `Skipped line${bad.length === 1 ? "" : "s"} ${bad.slice(0, 10).join(", ")}${bad.length > 10 ? ` and ${bad.length - 10} more` : ""}: each line needs a value above 0, a term from 1 to 120 months and, if any, fees of 0 or more.` : "";
  avgHow.textContent = n ? `Average ACV is ${usd(sum("acv"))} / ${n.toLocaleString("en-US")}. ${skip}`.trim() : skip || "Paste at least one contract to see the average.";
};
f.addEventListener("input", calc);
f.addEventListener("submit", (e) => e.preventDefault());
g.addEventListener("input", avg);
calc();
avg();
