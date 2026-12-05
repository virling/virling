const f = document.getElementById("mw"), out = document.getElementById("mw-out"), ch = document.getElementById("mw-chart"), fx = document.getElementById("mw-formula");
const pct = (n) => (n * 100).toLocaleString("en-US", { maximumFractionDigits: 2 }) + "%";
const usd = (n) => { const a = Math.abs(n), d = a < 100 && a % 1 ? 2 : 0; return (n < 0 ? "-$" : "$") + a.toLocaleString("en-US", { minimumFractionDigits: d, maximumFractionDigits: d }); };
const v = (x) => Math.max(0, +x.value || 0);
const chart = (steps, peak) => {
  const W = 720, H = 280, top = 28, bot = 36, slot = W / steps.length, bw = 60, y = (x) => top + (1 - x / peak) * (H - top - bot);
  let lvl = 0, g = "";
  steps.forEach(([name, val, kind], i) => {
    const lo = kind === "total" ? 0 : kind === "gain" ? lvl : lvl - val, hi = kind === "total" ? val : kind === "gain" ? lvl + val : lvl;
    lvl = kind === "total" ? val : kind === "gain" ? hi : lo;
    const x = i * slot + (slot - bw) / 2, fill = kind === "total" ? "#0e1116" : kind === "gain" ? "#e8471c" : "#6b717c", txt = kind === "total" ? usd(val) : (kind === "gain" ? "+" : "-") + usd(val);
    g += `<rect x="${x}" y="${y(hi)}" width="${bw}" height="${Math.max(1, y(lo) - y(hi))}" rx="3" fill="${fill}"/>`;
    g += `<text x="${x + bw / 2}" y="${y(hi) - 8}" text-anchor="middle" font-size="13" font-weight="600" fill="#0e1116">${txt}</text>`;
    g += `<text x="${x + bw / 2}" y="${H - 12}" text-anchor="middle" font-size="13" fill="#4b515c">${name}</text>`;
    if (i < steps.length - 1) g += `<line x1="${x + bw}" x2="${x + slot}" y1="${y(lvl)}" y2="${y(lvl)}" stroke="#d6d7d1" stroke-dasharray="3 3"/>`;
  });
  return `<svg viewBox="0 0 ${W} ${H}" width="100%" style="min-width:560px;font-family:inherit" role="img" aria-label="MRR waterfall from ${usd(steps[0][1])} to ${usd(lvl)}"><line x1="0" x2="${W}" y1="${y(0)}" y2="${y(0)}" stroke="#e4e4df"/>${g}</svg>`;
};
const calc = () => {
  const s = v(f.start), n = v(f.new), e = v(f.exp), r = v(f.react), c = v(f.con), l = v(f.churn);
  const ok = s > 0 && c + l <= s, net = n + e + r - c - l, end = s + net;
  const stats = [["Ending MRR", ok ? usd(end) : "No data"], ["Net new MRR", ok ? usd(net) : "No data"], ["Net MRR growth rate", ok ? pct(net / s) : "No data"]];
  out.innerHTML = stats.map(([k, x]) => `<div><span class="dim">${k}</span><b>${x}</b></div>`).join("");
  if (!ok) { ch.innerHTML = ""; fx.textContent = "Enter a starting MRR above zero, with contraction and churned MRR no larger than it."; return; }
  ch.innerHTML = chart([["Start", s, "total"], ["New", n, "gain"], ["Expansion", e, "gain"], ["Reactivated", r, "gain"], ["Contraction", c, "loss"], ["Churned", l, "loss"], ["End", end, "total"]], s + n + e + r);
  fx.innerHTML = `<code>Ending MRR = ${usd(s)} + ${usd(n)} + ${usd(e)} + ${usd(r)} - ${usd(c)} - ${usd(l)} = ${usd(end)}</code><br><code>Net MRR growth rate = ${usd(net)} / ${usd(s)} = ${pct(net / s)}</code>`;
};
f.addEventListener("input", calc);
f.addEventListener("submit", (ev) => ev.preventDefault());
calc();
