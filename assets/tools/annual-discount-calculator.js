const f = document.getElementById("ad"), out = document.getElementById("ad-out"), note = document.getElementById("ad-note");
const usd = (n) => (n < 0 ? "-$" : "$") + Math.abs(n).toLocaleString("en-US", { minimumFractionDigits: 2, maximumFractionDigits: 2 });
const num = (n, d) => n.toLocaleString("en-US", { maximumFractionDigits: d });
const round = (n) => Math.round(n * 100) / 100;
const v = (n) => Math.max(0, +f.elements[n].value || 0);
const calc = () => {
  const p = v("price"), a = v("annual"), c = Math.min(v("churn"), 100) / 100;
  const be = p > 0 ? a / p : 0;
  const year = c > 0 ? (p * (1 - Math.pow(1 - c, 12))) / c : p * 12;
  out.innerHTML = [["Annual price", usd(a)], ["Effective monthly price", usd(a / 12)], ["Months collected up front", p > 0 ? num(be, 1) : "-"], ["Break-even lifetime", p > 0 ? num(be, 1) + " months" : "-"], ["Average monthly lifetime", c > 0 ? num(1 / c, 1) + " months" : "No churn"], ["Expected first-year monthly revenue", usd(year)]].map(([k, x]) => `<div><span class="dim">${k}</span><b>${x}</b></div>`).join("");
  const d = a - year;
  note.textContent = p <= 0 ? "Enter a monthly price to compare the plans." : Math.abs(d) < 0.005 ? "In the first year an annual customer pays the same as the average monthly customer." : `In the first year an annual customer pays ${usd(Math.abs(d))} ${d > 0 ? "more" : "less"} than the average monthly customer at this churn rate.`;
};
f.addEventListener("input", (e) => {
  const p = v("price");
  if (e.target.name === "annual") f.elements.disc.value = p > 0 ? round((1 - v("annual") / (p * 12)) * 100) : 0;
  else f.elements.annual.value = round(p * 12 * (1 - Math.min(v("disc"), 100) / 100));
  calc();
});
f.addEventListener("submit", (e) => e.preventDefault());
calc();
