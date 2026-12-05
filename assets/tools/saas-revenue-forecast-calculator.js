const f = document.getElementById("fc"), out = document.getElementById("fc-out"), how = document.getElementById("fc-how"), rows = document.getElementById("fc-rows");
const usd = (n) => (n < 0 ? "-$" : "$") + Math.round(Math.abs(n)).toLocaleString("en-US");
const pct = (n) => +n.toFixed(2) + "%";
const calc = () => {
  const v = (n) => Math.max(+f.elements[n].value || 0, 0);
  const s0 = v("mrr"), n0 = v("new"), g = Math.max(+f.elements.growth.value || 0, -100) / 100, c = Math.min(v("churn"), 100) / 100, e = v("exp") / 100, m = Math.min(Math.max(Math.round(v("months")), 1), 36);
  let s = s0, added = 0, html = "";
  for (let i = 1; i <= m; i++) {
    const nw = n0 * Math.pow(1 + g, i - 1), ex = s * e, ch = s * c, end = s + nw + ex - ch;
    html += `<tr><td>${i}</td><td>${usd(s)}</td><td>${usd(nw)}</td><td>${usd(ex)}</td><td>${usd(ch)}</td><td><b>${usd(end)}</b></td></tr>`;
    added += nw; s = end;
  }
  rows.innerHTML = html;
  out.innerHTML = [["Ending MRR", usd(s)], ["Ending ARR", usd(s * 12)], ["Growth over " + m + (m === 1 ? " month" : " months"), s0 > 0 ? pct((s / s0 - 1) * 100) : "No data"], ["New MRR added", usd(added)]].map(([k, x]) => `<div><span class="dim">${k}</span><b>${x}</b></div>`).join("");
  how.textContent = `Each month: starting MRR + new MRR + ${pct(e * 100)} expansion - ${pct(c * 100)} churn. Ending ARR = ${usd(s)} × 12 = ${usd(s * 12)}.`;
};
f.addEventListener("input", calc);
f.addEventListener("submit", (e) => e.preventDefault());
calc();
