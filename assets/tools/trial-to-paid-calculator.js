const f = document.getElementById("ttp"), body = document.getElementById("ttp-rows"), sum = document.getElementById("ttp-sum"), out = document.getElementById("ttp-out");
const pct = (n) => (n * 100).toFixed(2) + "%";
const num = (n) => n.toLocaleString("en-US");
const esc = (s) => s.replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]);
const add = (name, t, p) => {
  const tr = document.createElement("tr");
  tr.innerHTML = `<td><input name="name" type="text" aria-label="Channel" value="${esc(name)}"></td><td><input name="t" type="number" min="0" step="1" aria-label="Trials started" value="${t}"></td><td><input name="p" type="number" min="0" step="1" aria-label="Trials that paid" value="${p}"></td><td><button class="btn sm light" type="button" data-rm>Remove</button></td>`;
  body.appendChild(tr);
};
const rate = (x) => (x.t <= 0 ? "No data" : x.p > x.t ? "More paid than started" : pct(x.p / x.t));
const calc = () => {
  const trs = [...body.rows];
  trs.forEach((tr) => (tr.querySelector("[data-rm]").disabled = trs.length < 2));
  const rows = trs.map((tr, i) => {
    const q = (n) => tr.querySelector(`[name=${n}]`);
    return { name: q("name").value.trim() || "Channel " + (i + 1), t: +q("t").value, p: +q("p").value };
  });
  const tot = rows.reduce((a, x) => ({ name: "Total", t: a.t + x.t, p: a.p + x.p }), { t: 0, p: 0 });
  out.innerHTML = rows.concat(tot).map((x) => {
    const b = (s) => (x === tot ? `<b>${s}</b>` : s);
    return `<tr><th scope="row">${esc(x.name)}</th><td>${b(num(x.t))}</td><td>${b(num(x.p))}</td><td>${b(rate(x))}</td></tr>`;
  }).join("");
  sum.innerHTML = [["Trial to paid rate", rate(tot)], ["Trials started", num(tot.t)], ["Trials that paid", num(tot.p)], ["Formula", `${num(tot.p)} / ${num(tot.t)} &times; 100%`]].map(([k, x]) => `<div><span class="dim">${k}</span><b>${x}</b></div>`).join("");
};
body.addEventListener("click", (e) => { const b = e.target.closest("[data-rm]"); if (b && body.rows.length > 1) { b.closest("tr").remove(); calc(); } });
document.getElementById("ttp-add").addEventListener("click", () => { add("", 0, 0); calc(); body.lastElementChild.querySelector("input").focus(); });
f.addEventListener("input", calc);
f.addEventListener("submit", (e) => e.preventDefault());
add("Organic search", 120, 30);
add("Communities", 200, 16);
add("AI assistants", 25, 9);
calc();
