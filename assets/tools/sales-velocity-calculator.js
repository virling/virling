const f = document.getElementById("sv"), out = document.getElementById("sv-out"), how = document.getElementById("sv-how"), lev = document.getElementById("sv-lev");
const g = document.getElementById("ch"), body = document.getElementById("ch-rows"), chOut = document.getElementById("ch-out"), chHow = document.getElementById("ch-how");
const usd = (n) => { const d = n < 100 ? 2 : 0; return "$" + n.toLocaleString("en-US", { minimumFractionDigits: d, maximumFractionDigits: d }); };
const num = (n) => n.toLocaleString("en-US", { maximumFractionDigits: 2 });
const esc = (s) => s.replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]);
const stats = (rows) => rows.map(([k, x]) => `<div><span class="dim">${k}</span><b>${x}</b></div>`).join("");
const check = (n, d, w, c) => !(n > 0 && n <= 1e6) ? "Enter open opportunities above 0, up to 1 million."
  : !(d > 0 && d <= 1e9) ? "Enter a deal value above 0, up to 1 billion."
  : !(w > 0 && w <= 100) ? "Enter a win rate above 0, up to 100%."
  : !(c >= 1 && c <= 3650) ? "Enter a sales cycle from 1 to 3,650 days." : "";
const vel = (n, d, w, c) => n * d * w / 100 / c;
const calc = () => {
  const [n, d, w, c] = ["n", "d", "w", "c"].map((k) => f.elements[k].valueAsNumber);
  const err = check(n, d, w, c);
  lev.hidden = !!err;
  how.textContent = err;
  if (err) { out.innerHTML = ""; return; }
  const v = vel(n, d, w, c), w2 = Math.min(100, w * 1.1);
  const rows = [
    [`Open opportunities ${num(n)} to ${num(n * 1.1)}`, vel(n * 1.1, d, w, c)],
    [`Deal value ${usd(d)} to ${usd(d * 1.1)}`, vel(n, d * 1.1, w, c)],
    [w < 100 ? `Win rate ${num(w)}% to ${num(w2)}%` : "Win rate is already 100%", vel(n, d, w2, c)],
    [`Sales cycle ${num(c)} to ${num(c * 0.9)} days`, vel(n, d, w, c * 0.9)],
  ];
  const top = rows[3];
  out.innerHTML = stats([["Revenue per day", usd(v)], ["Revenue per month", usd(v * 30)], ["Biggest 10 percent change", "Shorter cycle"]]);
  how.textContent = `${num(n)} opportunities × ${usd(d)} × ${num(w)}% / ${num(c)} days = ${usd(v)} per day. Times 30 is ${usd(v * 30)} per month. A cycle 10 percent shorter adds most: ${usd(top[1] - v)} per day.`;
  lev.tBodies[0].innerHTML = rows.map((r) => `<tr${r === top ? ' style="background:var(--revenue-soft)"' : ""}><th scope="row">${r[0]}</th><td>${usd(r[1])}</td><td>${usd(r[1] - v)}${r === top ? ' <span class="dim">most</span>' : ""}</td></tr>`).join("");
};
const cell = (name, label, v) => `<td data-l="${label}"><input name="${name}" type="number" min="0" step="any" aria-label="${label}" value="${v}"></td>`;
const add = (name, n, d, w, c) => {
  const tr = document.createElement("tr");
  tr.innerHTML = `<td data-l="Channel"><input name="name" type="text" aria-label="Channel" value="${esc(name)}"></td>${cell("n", "Open opportunities", n)}${cell("d", "Deal value ($)", d)}${cell("w", "Win rate (%)", w)}${cell("c", "Cycle (days)", c)}<td data-l="Per day" data-o></td><td data-l="Per month" data-o></td><td><button class="btn sm light" type="button" data-rm>Remove</button></td>`;
  body.appendChild(tr);
};
const channels = () => {
  const trs = [...body.rows], ok = [], bad = [];
  trs.forEach((tr, i) => {
    tr.querySelector("[data-rm]").disabled = trs.length < 2;
    const q = ["n", "d", "w", "c"].map((k) => tr.querySelector(`[name=${k}]`)), [a, b] = tr.querySelectorAll("[data-o]");
    const name = tr.querySelector("[name=name]").value.trim() || "Channel " + (i + 1);
    a.textContent = b.textContent = tr.style.background = "";
    if (q.every((x) => x.value === "" && !x.validity.badInput)) return;
    const x = q.map((e) => e.valueAsNumber), err = check(...x);
    if (err) { bad.push(`${name}: ${err}`); return; }
    const v = vel(...x);
    a.textContent = usd(v);
    b.textContent = usd(v * 30);
    ok.push({ tr, name, v });
  });
  const total = ok.reduce((s, x) => s + x.v, 0), best = ok.reduce((m, x) => (!m || x.v > m.v ? x : m), null);
  if (ok.length > 1) best.tr.style.background = "var(--revenue-soft)";
  chOut.innerHTML = ok.length ? stats([["All channels per day", usd(total)], ["All channels per month", usd(total * 30)], ["Fastest channel", esc(best.name)]]) : "";
  chHow.textContent = [ok.length > 1 ? `${best.name}: ${num(Math.round(best.v / total * 1000) / 10)}% of the revenue per day, the largest share.` : "", ...bad, ok.length || bad.length ? "" : "Fill in a row to see its sales velocity."].filter(Boolean).join(" ");
};
body.addEventListener("click", (e) => { const b = e.target.closest("[data-rm]"); if (b && body.rows.length > 1) { b.closest("tr").remove(); channels(); document.getElementById("ch-add").focus(); } });
document.getElementById("ch-add").addEventListener("click", () => { add("", "", "", "", ""); channels(); body.lastElementChild.querySelector("input").focus(); });
[f, g].forEach((x) => x.addEventListener("submit", (e) => e.preventDefault()));
f.addEventListener("input", calc);
g.addEventListener("input", channels);
add("Organic search", 20, 5000, 25, 50);
add("Outbound email", 10, 8000, 10, 100);
add("Referrals", 10, 6000, 40, 40);
calc();
channels();
