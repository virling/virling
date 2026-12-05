const f = document.getElementById("net"), out = document.getElementById("net-out");
const pct = (n) => (n * 100).toLocaleString("en-US", { maximumFractionDigits: 2 }) + "%";
const usd = (n) => (n < 0 ? "-$" : "$") + Math.abs(n).toLocaleString("en-US", { minimumFractionDigits: 2, maximumFractionDigits: 2 });
const calc = () => {
  const g = +f.gross.value, d = +f.disc.value, r = +f.refunds.value, c = +f.cb.value, o = +f.orders.value, p = +f.pct.value / 100, x = +f.fixed.value;
  const ok = g > 0 && d >= 0 && d <= g && r >= 0 && c >= 0 && o >= 0 && p >= 0 && p <= 1 && x >= 0;
  const fees = (g - d) * p + o * x, net = g - d - r - c - fees;
  const line = (v) => (ok ? "-" + usd(v) + " (" + pct(v / g) + " of gross)" : "No data");
  const rows = [
    ["Gross sales", g > 0 ? usd(g) : "No data"],
    ["Discounts", line(d)],
    ["Refunds", line(r)],
    ["Chargebacks", line(c)],
    ["Payment and platform fees", line(fees)],
    ["Net revenue", ok ? usd(net) : "No data"],
    ["Share of gross kept", ok ? pct(net / g) : "No data"],
  ];
  out.innerHTML = rows.map(([k, v]) => `<div><span class="dim">${k}</span><b>${v}</b></div>`).join("");
};
f.addEventListener("input", calc);
f.addEventListener("submit", (e) => e.preventDefault());
calc();
