const f = document.getElementById("esv"), out = document.getElementById("esv-out");
const usd = (n) => "$" + n.toLocaleString("en-US", { minimumFractionDigits: 2, maximumFractionDigits: 2 });
const calc = () => {
  const n = +f.elements.list.value, s = +f.elements.sends.value, c = +f.elements.ctr.value / 100, v = +f.elements.cvr.value / 100, a = +f.elements.aov.value, m = +f.elements.months.value;
  const monthly = n * s * c * v * a, per = n > 0 ? monthly / n : 0;
  const rows = [
    ["Email revenue per month", usd(monthly)],
    ["Revenue per subscriber per month", n > 0 ? usd(per) : "No data"],
    ["Revenue per subscriber per year", n > 0 ? usd(per * 12) : "No data"],
    ["What a new subscriber is worth", n > 0 ? usd(per * m) : "No data"],
  ];
  out.innerHTML = rows.map(([k, x]) => `<div><span class="dim">${k}</span><b>${x}</b></div>`).join("");
};
f.addEventListener("input", calc);
f.addEventListener("submit", (e) => e.preventDefault());
calc();
