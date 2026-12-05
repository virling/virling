const f = document.getElementById("roi"), body = document.getElementById("roi-rows"), tot = document.getElementById("roi-total"), sum = document.getElementById("roi-sum"), out = document.getElementById("roi-out"), addBtn = document.getElementById("roi-add"), MAX = 8;
const usd = (n) => (Math.round(n) < 0 ? "-$" : "$") + Math.abs(n).toLocaleString("en-US", { maximumFractionDigits: 0 });
const pct = (n) => (n * 100).toLocaleString("en-US", { maximumFractionDigits: 1 }) + "%";
const esc = (s) => s.replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]);
const add = (name, s, r, m) => {
  const tr = document.createElement("tr");
  tr.innerHTML = `<td><input name="name" type="text" aria-label="Channel" value="${esc(name)}"></td><td><input name="s" type="number" min="0" step="0.01" aria-label="Spend" value="${s}"></td><td><input name="r" type="number" min="0" step="0.01" aria-label="Revenue" value="${r}"></td><td><input name="m" type="number" min="0" max="100" step="0.1" aria-label="Gross margin" value="${m}"></td><td data-o></td><td><button class="btn sm light" type="button" data-rm>Remove</button></td>`;
  body.appendChild(tr);
};
const calc = () => {
  const trs = [...body.rows];
  trs.forEach((tr) => (tr.querySelector("[data-rm]").disabled = trs.length < 2));
  addBtn.disabled = trs.length >= MAX;
  document.getElementById("roi-left").textContent = trs.length >= MAX ? "Up to " + MAX + " channels" : "";
  const rows = trs.map((tr, i) => {
    const q = (n) => tr.querySelector(`[name=${n}]`);
    const s = Math.max(0, +q("s").value || 0), r = Math.max(0, +q("r").value || 0), m = Math.min(100, Math.max(0, +q("m").value || 0)) / 100;
    return { tr, name: q("name").value.trim() || "Channel " + (i + 1), s, r, g: r * m, p: r * m - s };
  });
  const t = rows.reduce((a, c) => ({ s: a.s + c.s, r: a.r + c.r, g: a.g + c.g, p: a.p + c.p }), { s: 0, r: 0, g: 0, p: 0 });
  rows.forEach((c) => (c.tr.querySelector("[data-o]").textContent = c.s > 0 ? pct(c.p / c.s) : "No spend"));
  tot.innerHTML = `<tr><th scope="row">Total</th><td><b>${usd(t.s)}</b></td><td><b>${usd(t.r)}</b></td><td>${t.r > 0 ? pct(t.g / t.r) : ""}</td><td><b>${t.s > 0 ? pct(t.p / t.s) : "No spend"}</b></td><td></td></tr>`;
  const ranked = rows.filter((c) => c.s > 0).sort((a, b) => b.p / b.s - a.p / a.s), rest = rows.filter((c) => c.s === 0);
  sum.innerHTML = [["Total ROI", t.s > 0 ? pct(t.p / t.s) : "No data"], [t.p < 0 ? "Total loss" : "Total profit", t.s > 0 || t.r > 0 ? usd(t.p) : "No data"], ["Best ROI channel", ranked.length ? esc(ranked[0].name) : "No data"]].map(([k, v]) => `<div><span class="dim">${k}</span><b>${v}</b></div>`).join("");
  out.innerHTML = "<thead><tr><th>Rank</th><th>Channel</th><th>Gross profit</th><th>Profit after spend</th><th>ROI</th></tr></thead><tbody>" + ranked.map((c, i) => `<tr${i === 0 && c.p > 0 ? ' style="background:var(--revenue-soft)"' : ""}><td>${i + 1}</td><th>${esc(c.name)}</th><td>${usd(c.g)}</td><td>${usd(c.p)}</td><td><b>${pct(c.p / c.s)}</b></td></tr>`).join("") + rest.map((c) => `<tr><td></td><th>${esc(c.name)}</th><td>${usd(c.g)}</td><td>${usd(c.p)}</td><td>No spend</td></tr>`).join("") + "</tbody>";
};
body.addEventListener("click", (e) => { const b = e.target.closest("[data-rm]"); if (b && body.rows.length > 1) { b.closest("tr").remove(); calc(); } });
addBtn.addEventListener("click", () => { if (body.rows.length >= MAX) return; add("", 0, 0, 70); calc(); body.lastElementChild.querySelector("input").focus(); });
f.addEventListener("input", calc);
f.addEventListener("submit", (e) => e.preventDefault());
add("Paid search", 5000, 12000, 70);
add("Content and SEO", 3000, 9000, 70);
add("Paid social", 4000, 7000, 70);
add("Newsletter sponsorships", 1500, 2000, 70);
calc();
