const f = document.getElementById("tv"), body = document.getElementById("tv-rows"), foot = document.getElementById("tv-total"), sum = document.getElementById("tv-sum"), add = document.getElementById("tv-add"), msg = document.getElementById("tv-status");
const usd = (n) => "$" + n.toLocaleString("en-US", { minimumFractionDigits: 2, maximumFractionDigits: 2 });
const esc = (s) => s.replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]);
const MAX = 6;
const row = (name = "", v = "", c = "", a = "") => {
  const tr = document.createElement("tr");
  tr.innerHTML = `<td><input name="n" type="text" aria-label="Channel name" placeholder="Channel"></td><td><input name="v" type="number" min="0" step="1" aria-label="Channel visitors"></td><td><input name="c" type="number" min="0" max="100" step="0.01" aria-label="Channel conversion rate"></td><td><input name="a" type="number" min="0" step="0.01" aria-label="Channel order value"></td><td data-rpv></td><td data-val></td><td><button class="lk" type="button" data-rm aria-label="Remove channel">Remove</button></td>`;
  [["n", name], ["v", v], ["c", c], ["a", a]].forEach(([k, x]) => (tr.querySelector(`[name=${k}]`).value = x));
  body.appendChild(tr);
  return tr;
};
[["Organic search", 8000, 2.5, 60], ["Paid social", 6000, 1, 40], ["Email", 2000, 4, 70], ["Referral", 4000, 2, 50]].forEach((x) => row(...x));
const calc = () => {
  const conv = +f.elements.conv.value / 100, val = +f.elements.val.value, vis = +f.elements.vis.value;
  const get = (tr, k) => tr.querySelector(`[name=${k}]`).value;
  const rows = [...body.rows].map((tr) => {
    const c = get(tr, "c") === "" ? conv : +get(tr, "c") / 100, a = get(tr, "a") === "" ? val : +get(tr, "a");
    return { tr, name: get(tr, "n").trim(), v: +get(tr, "v"), rpv: c * a };
  });
  let best = null, tv = 0, tval = 0;
  rows.forEach((x) => {
    const on = x.v > 0;
    if (on) { tv += x.v; tval += x.v * x.rpv; if (x.rpv > 0 && (!best || x.rpv > best.rpv)) best = x; }
    x.tr.querySelector("[data-rpv]").textContent = on ? usd(x.rpv) : "-";
    x.tr.querySelector("[data-val]").textContent = on ? usd(x.v * x.rpv) : "-";
  });
  rows.forEach((x) => (x.tr.style.background = x === best ? "var(--revenue-soft)" : ""));
  foot.innerHTML = tv > 0 ? `<tr><th scope="row">Sum of channels</th><td><b>${tv.toLocaleString("en-US")}</b></td><td></td><td></td><td><b>${usd(tval / tv)}</b></td><td><b>${usd(tval)}</b></td><td></td></tr>` : "";
  const rpv = conv * val;
  sum.innerHTML = [["Revenue per visitor", usd(rpv)], ["Monthly traffic value", usd(vis * rpv)], ["Yearly at this rate", usd(vis * rpv * 12)], ["Most valuable channel", best ? esc(best.name || "Unnamed") + " " + usd(best.rpv) : "No data"]].map(([k, x]) => `<div><span class="dim">${k}</span><b>${x}</b></div>`).join("");
  add.disabled = body.rows.length >= MAX;
  msg.textContent = body.rows.length >= MAX ? "That is the limit of 6 channels." : `${body.rows.length} of ${MAX} channels.`;
};
add.addEventListener("click", () => { if (body.rows.length < MAX) { row().querySelector("input").focus(); calc(); } });
body.addEventListener("click", (e) => { const b = e.target.closest("[data-rm]"); if (b) { b.closest("tr").remove(); calc(); } });
f.addEventListener("input", calc);
f.addEventListener("submit", (e) => e.preventDefault());
calc();
