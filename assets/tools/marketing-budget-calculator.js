const f = document.getElementById("mb"), body = document.getElementById("mb-rows"), tot = document.getElementById("mb-total"), sum = document.getElementById("mb-sum"), out = document.getElementById("mb-out"), addBtn = document.getElementById("mb-add"), MAX = 8;
const usd = (n) => (n < 0 ? "-$" : "$") + Math.abs(n).toLocaleString("en-US", { minimumFractionDigits: 0, maximumFractionDigits: 0 });
const sgn = (n) => (Math.round(n) > 0 ? "+" : "") + usd(Math.round(n) === 0 ? 0 : n);
const pct = (n) => (n * 100).toLocaleString("en-US", { maximumFractionDigits: 1 }) + "%";
const x = (n) => n.toFixed(2) + "x";
const esc = (s) => s.replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]);
const add = (name, s, r) => {
  const tr = document.createElement("tr");
  tr.innerHTML = `<td><input name="name" type="text" aria-label="Channel" value="${esc(name)}"></td><td><input name="s" type="number" min="0" step="0.01" aria-label="Spend" value="${s}"></td><td><input name="r" type="number" min="0" step="0.01" aria-label="Revenue" value="${r}"></td><td data-o></td><td><button class="btn sm light" type="button" data-rm>Remove</button></td>`;
  body.appendChild(tr);
};
const calc = () => {
  const trs = [...body.rows], budget = Math.max(0, +f.budget.value || 0);
  trs.forEach((tr) => (tr.querySelector("[data-rm]").disabled = trs.length < 2));
  addBtn.disabled = trs.length >= MAX;
  document.getElementById("mb-left").textContent = trs.length >= MAX ? "Up to " + MAX + " channels" : "";
  const rows = trs.map((tr, i) => {
    const q = (n) => tr.querySelector(`[name=${n}]`);
    return { tr, name: q("name").value.trim() || "Channel " + (i + 1), s: Math.max(0, +q("s").value || 0), r: Math.max(0, +q("r").value || 0) };
  });
  const t = rows.reduce((a, c) => ({ s: a.s + c.s, r: a.r + c.r }), { s: 0, r: 0 });
  const paid = rows.filter((c) => c.s > 0), paidRev = paid.reduce((a, c) => a + c.r, 0);
  let best = null;
  paid.forEach((c) => { if (!best || c.r / c.s > best.r / best.s) best = c; });
  rows.forEach((c) => {
    c.tr.querySelector("[data-o]").textContent = c.s > 0 ? x(c.r / c.s) : "No spend";
    c.tr.style.background = c === best && c.r > 0 ? "var(--revenue-soft)" : "";
  });
  tot.innerHTML = `<tr><th scope="row">Total</th><td><b>${usd(t.s)}</b></td><td><b>${usd(t.r)}</b></td><td><b>${t.s > 0 ? x(t.r / t.s) : "No spend"}</b></td><td></td></tr>`;
  sum.innerHTML = [["Blended ROAS", t.s > 0 ? x(t.r / t.s) : "No data"], ["Highest ROAS channel", best && best.r > 0 ? esc(best.name) : "No data"], ["Budget to split", usd(budget)]].map(([k, v]) => `<div><span class="dim">${k}</span><b>${v}</b></div>`).join("");
  const head = "<thead><tr><th>Channel</th><th>Share of spend</th><th>Share of revenue</th><th>Current spend</th><th>Suggested spend</th><th>Change</th></tr></thead><tbody>";
  out.innerHTML = head + rows.map((c) => {
    const sug = c.s > 0 && paidRev > 0 ? (budget * c.r) / paidRev : null;
    return `<tr><th>${esc(c.name)}</th><td>${t.s > 0 ? pct(c.s / t.s) : "No data"}</td><td>${t.r > 0 ? pct(c.r / t.r) : "No data"}</td><td>${usd(c.s)}</td><td>${sug === null ? (c.s > 0 ? "No revenue yet" : "Not split") : `<b>${usd(sug)}</b>`}</td><td>${sug === null ? "" : sgn(sug - c.s)}</td></tr>`;
  }).join("") + `<tr><th>Total</th><td>${t.s > 0 ? "100%" : ""}</td><td>${t.r > 0 ? "100%" : ""}</td><td><b>${usd(t.s)}</b></td><td><b>${paidRev > 0 ? usd(budget) : "No data"}</b></td><td>${paidRev > 0 ? sgn(budget - t.s) : ""}</td></tr></tbody>`;
};
body.addEventListener("click", (e) => { const b = e.target.closest("[data-rm]"); if (b && body.rows.length > 1) { b.closest("tr").remove(); calc(); } });
addBtn.addEventListener("click", () => { if (body.rows.length >= MAX) return; add("", 0, 0); calc(); body.lastElementChild.querySelector("input").focus(); });
f.addEventListener("input", calc);
f.addEventListener("submit", (e) => e.preventDefault());
add("Paid search", 4000, 12000);
add("Paid social", 3000, 6000);
add("Display", 2000, 2000);
add("Newsletter sponsorships", 1000, 5000);
calc();
