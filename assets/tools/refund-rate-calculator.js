const f = document.getElementById("refund"), out = document.getElementById("refund-out");
const pct = (n) => (n * 100).toLocaleString("en-US", { maximumFractionDigits: 2 }) + "%";
const usd = (n) => "$" + n.toLocaleString("en-US", { minimumFractionDigits: 2, maximumFractionDigits: 2 });
const num = (n) => n.toLocaleString("en-US", { maximumFractionDigits: 1 });
const calc = () => {
  const o = +f.orders.value, r = +f.rev.value, n = +f.refunds.value, a = +f.refunded.value, t = +f.aim.value / 100;
  const c = o > 0 && n <= o ? n / o : NaN, v = r > 0 && a <= r ? a / r : NaN, ok = f.aim.value !== "" && t >= 0 && t <= 1;
  const rows = [];
  rows.push(["Refund rate by count", c >= 0 ? pct(c) : "No data"]);
  rows.push(["Refund rate by revenue", v >= 0 ? pct(v) : "No data"]);
  rows.push(["Net revenue after refunds", v >= 0 ? usd(r - a) : "No data"]);
  rows.push(["Refunds allowed at target", ok && o > 0 ? num(o * t) + " orders" : "No data"]);
  rows.push(["Amount allowed at target", ok && r > 0 ? usd(r * t) : "No data"]);
  out.innerHTML = rows.map(([k, x]) => `<div><span class="dim">${k}</span><b>${x}</b></div>`).join("");
};
f.addEventListener("input", calc);
f.addEventListener("submit", (e) => e.preventDefault());
calc();
