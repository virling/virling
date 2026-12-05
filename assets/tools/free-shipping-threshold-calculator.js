const f = document.getElementById("fs"), out = document.getElementById("fs-out");
const usd = (n) => (n < 0 ? "-$" : "$") + Math.abs(n).toLocaleString("en-US", { minimumFractionDigits: 2, maximumFractionDigits: 2 });
const pc = (x) => +(x * 100).toFixed(1) + "%";
const share = (gap, m, s) => gap <= 0 || m <= 0 ? "Not reachable" : s / (gap * m) > 1 ? "Not reachable (" + pc(s / (gap * m)) + ")" : pc(s / (gap * m));
const calc = () => {
  const n = (k) => Math.max(+f.elements[k].value || 0, 0), a = n("aov"), m = Math.min(n("margin"), 100) / 100, s = n("ship"), t = n("thr");
  const before = a * m, after = t * m - s, ok = a > 0 && t > 0;
  const rows = [["Extra order value needed", ok ? usd(Math.max(t - a, 0)) : "No data"], ["Margin per order before", a > 0 ? usd(before) : "No data"], ["Margin per order after", ok ? usd(after) + " (" + (after >= before ? "+" : "") + usd(after - before) + ")" : "No data"], ["Share of orders that must move up", ok ? share(t - a, m, s) : "No data"], ["Lowest threshold that covers shipping", a > 0 && m > 0 ? usd(a + s / m) : "No data"]];
  out.innerHTML = rows.map(([k, x]) => `<div><span class="dim">${k}</span><b>${x}</b></div>`).join("");
  document.getElementById("fs-rows").innerHTML = [10, 20, 30, 40, 50].map((x) => {
    const th = Math.ceil(a / 5) * 5 + x;
    return `<tr><th scope="row">${a > 0 ? usd(th) : "No data"}</th><td>${a > 0 ? usd(th - a) : "No data"}</td><td>${a > 0 ? usd(th * m - s) : "No data"}</td><td>${a > 0 ? share(th - a, m, s) : "No data"}</td></tr>`;
  }).join("");
};
f.addEventListener("input", calc);
f.addEventListener("submit", (e) => e.preventDefault());
calc();
