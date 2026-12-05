const f = document.getElementById("run"), out = document.getElementById("run-out"), read = document.getElementById("run-read");
const usd = (n) => { const a = Math.abs(n), d = a < 100 && a % 1 ? 2 : 0; return (n < 0 ? "-$" : "$") + a.toLocaleString("en-US", { minimumFractionDigits: d, maximumFractionDigits: d }); };
const day = new Date();
const when = (m) => `month ${m} (${new Date(day.getFullYear(), day.getMonth() + m, 1).toLocaleDateString("en-US", { month: "short", year: "numeric" })})`;
const cap = (s) => s[0].toUpperCase() + s.slice(1);
const MAX = 120;
const problem = (v) => {
  const bad = Object.values(v).some((n) => n === null);
  if (bad) return "Enter a number in all four fields to see your runway. Use 0 for revenue or growth if there is none.";
  if (v.cash <= 0) return "Enter cash above zero to see how long it lasts.";
  if (v.costs <= 0) return "Enter monthly costs above zero. With no costs there is nothing to use up the cash.";
  if (v.revenue < 0) return "Monthly revenue cannot be negative. Use 0 if there is none yet.";
  if (v.growth < -100 || v.growth > 1000) return "Enter monthly growth between -100% and 1000%.";
  if (Math.max(v.cash, v.costs, v.revenue) > 1e12) return "Enter amounts of at most $1 trillion.";
  return "";
};
const walk = ({ cash, costs, revenue, growth }) => {
  const r = { even: 0, dip: 0, end: 0, runway: 0, low: cash };
  let left = cash, rev = revenue;
  for (let m = 1; m <= MAX; m++) {
    const burn = costs - rev;
    if (burn <= 0 && !r.even) r.even = m;
    if (burn > 0 && r.even && !r.dip) r.dip = m;
    if (burn > 0 && left - burn <= 1e-6) { r.end = m; r.runway = m - 1 + left / burn; r.low = 0; break; }
    left -= burn;
    r.low = Math.min(r.low, left);
    if (r.even && growth >= 0) break;
    rev *= 1 + growth / 100;
  }
  return r;
};
const calc = () => {
  const num = (n) => { const i = f.elements[n]; return i.value === "" || !Number.isFinite(+i.value) ? null : +i.value; };
  const v = { cash: num("cash"), costs: num("costs"), revenue: num("revenue"), growth: num("growth") };
  const msg = problem(v), show = (rows) => { out.innerHTML = rows.map(([n, x]) => `<div><span class="dim">${n}</span><b>${x}</b></div>`).join(""); };
  if (msg) {
    show([["Net burn in month 1", "No data"], ["Runway", "No data"], ["Cash runs out", "No data"]]);
    read.textContent = msg;
    return;
  }
  const r = walk(v), burn = v.costs - v.revenue, safe = r.even && v.growth >= 0;
  const gap = v.growth < 0 ? ", and revenue is shrinking" : ", before revenue reaches costs";
  const long = Math.min(+r.runway.toFixed(1), r.end);
  show([
    ["Net burn in month 1", burn > 0 ? usd(burn) : "None"],
    ["Runway", r.end ? (long ? `${long} ${long === 1 ? "month" : "months"}` : "Under 0.1 months") : safe ? "No end" : "Over 10 years"],
    r.end ? ["Cash runs out", cap(when(r.end))] : safe ? ["Breaks even", r.even === 1 ? "Already" : cap(when(r.even))] : ["Cash runs out", "Not within 10 years"],
    ["Lowest cash balance", usd(r.low)],
  ]);
  const profit = r.even === 1 ? (burn < 0 ? `Revenue is ${usd(-burn)} a month above costs today` : "Revenue covers costs exactly today") : "";
  const falls = r.dip ? `, but it is shrinking and falls below costs in ${when(r.dip)}` : "";
  read.textContent = r.end ? `${profit ? profit + falls + ". " : ""}Cash runs out in ${when(r.end)}${profit ? "" : v.growth === 0 || v.revenue === 0 ? `: ${usd(v.cash)} / ${usd(burn)} of net burn a month` : gap}.`
    : safe && profit ? `${profit} and is not shrinking, so the cash never runs out.`
    : safe ? `Revenue reaches costs in ${when(r.even)}, before the cash is gone. If growth holds until then, the cash never runs out.`
    : profit ? `${profit}${falls}. The cash still lasts more than 10 years.`
    : "The cash lasts more than 10 years, which is as far as this calculator looks.";
};
f.addEventListener("input", calc);
f.addEventListener("submit", (e) => e.preventDefault());
calc();
