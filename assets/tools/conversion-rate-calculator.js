const f = document.getElementById("conv"), body = document.getElementById("conv-rows"), sum = document.getElementById("conv-sum"), out = document.getElementById("conv-out");
const usd = (n) => "$" + n.toLocaleString("en-US", { minimumFractionDigits: n < 100 ? 2 : 0, maximumFractionDigits: n < 100 ? 2 : 0 });
const pct = (n) => (n * 100).toFixed(2) + "%";
const esc = (s) => s.replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]);
const add = (name, v, c, r) => {
  const tr = document.createElement("tr");
  tr.innerHTML = `<td><input name="name" type="text" aria-label="Channel" value="${esc(name)}"></td><td><input name="v" type="number" min="0" step="1" aria-label="Visitors" value="${v}"></td><td><input name="c" type="number" min="0" step="1" aria-label="Paying customers" value="${c}"></td><td><input name="r" type="number" min="0" step="0.01" aria-label="Revenue" value="${r}"></td><td><button class="btn sm light" type="button" data-rm>Remove</button></td>`;
  body.appendChild(tr);
};
const calc = () => {
  const trs = [...body.rows];
  trs.forEach((tr) => (tr.querySelector("[data-rm]").disabled = trs.length < 2));
  const rows = trs.map((tr, i) => {
    const q = (n) => tr.querySelector(`[name=${n}]`);
    return { name: q("name").value.trim() || "Channel " + (i + 1), v: +q("v").value, c: +q("c").value, r: +q("r").value };
  });
  const t = rows.reduce((a, x) => ({ name: "Total", v: a.v + x.v, c: a.c + x.c, r: a.r + x.r }), { v: 0, c: 0, r: 0 });
  let best = null;
  rows.forEach((x) => { if (x.v > 0 && x.r > 0 && (!best || x.r / x.v > best.r / best.v)) best = x; });
  const cells = (x) => [x.v > 0 ? pct(x.c / x.v) : "No data", x.v > 0 ? usd(x.r / x.v) : "No data", x.c > 0 ? usd(x.r / x.c) : "No data"];
  out.innerHTML = rows.concat(t).map((x) => {
    const on = x === best, tot = x === t;
    return `<tr${on ? ' style="background:var(--revenue-soft)"' : ""}><th scope="row">${esc(x.name)}${on ? ' <span class="dim">best</span>' : ""}</th>${cells(x).map((s) => `<td>${tot ? `<b>${s}</b>` : s}</td>`).join("")}</tr>`;
  }).join("");
  const [cr, rpv, aov] = cells(t);
  sum.innerHTML = [["Conversion rate", cr], ["Revenue per visitor", rpv], ["Average order value", aov], ["Best channel", best ? esc(best.name) : "No data"]].map(([k, x]) => `<div><span class="dim">${k}</span><b>${x}</b></div>`).join("");
};
body.addEventListener("click", (e) => { const b = e.target.closest("[data-rm]"); if (b && body.rows.length > 1) { b.closest("tr").remove(); calc(); } });
document.getElementById("conv-add").addEventListener("click", () => { add("", 0, 0, 0); calc(); body.lastElementChild.querySelector("input").focus(); });
f.addEventListener("input", calc);
f.addEventListener("submit", (e) => e.preventDefault());
add("Organic search", 4000, 60, 3000);
add("Paid search", 2500, 25, 1500);
add("Newsletter", 800, 24, 1920);
calc();
