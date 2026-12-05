const f = document.getElementById("sc"), body = document.getElementById("sc-rows"), sum = document.getElementById("sc-sum"), note = document.getElementById("sc-note");
const esc = (s) => s.replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]);
const iso = (d) => d.toISOString().slice(0, 10);
const parse = (s) => new Date(s + "T00:00:00Z");
const fmt = (s) => parse(s).toLocaleDateString("en-US", { month: "short", day: "numeric", year: "numeric", timeZone: "UTC" });
const now = new Date(), today = iso(new Date(Date.UTC(now.getFullYear(), now.getMonth(), now.getDate())));
const days = (n) => (n === 1 ? "1 day" : (Math.round(n * 10) / 10).toLocaleString("en-US") + " days");
const dateCell = (name, label, v) => `<td><div class="sc-date" data-cal><input type="hidden" name="${name}" value="${v}"><button type="button" aria-haspopup="dialog" aria-expanded="false" aria-label="${label}"${v ? "" : ' class="empty"'}>${v ? fmt(v) : "Pick a date"}</button></div></td>`;
const add = (name, a, b) => {
  const tr = document.createElement("tr");
  tr.innerHTML = `<td><input name="name" type="text" aria-label="Deal" value="${esc(name)}"></td>${dateCell("a", "First touch date", a)}${dateCell("b", "Close date", b)}<td data-days></td><td><button class="btn sm light" type="button" data-rm>Remove</button></td>`;
  body.appendChild(tr);
};
const calc = () => {
  const trs = [...body.rows];
  const out = [];
  trs.forEach((tr) => {
    tr.querySelector("[data-rm]").disabled = trs.length < 2;
    const a = tr.querySelector("[name=a]").value, b = tr.querySelector("[name=b]").value;
    const n = a && b ? Math.round((parse(b) - parse(a)) / 864e5) : null;
    tr.querySelector("[data-days]").textContent = n === null ? "" : n < 0 ? "Close before first touch" : n;
    if (n !== null && n >= 0) out.push(n);
  });
  out.sort((x, y) => x - y);
  const k = out.length, mid = k >> 1;
  const avg = k ? out.reduce((s, x) => s + x, 0) / k : 0, med = k ? (k % 2 ? out[mid] : (out[mid - 1] + out[mid]) / 2) : 0, max = k ? out[k - 1] : 0;
  const win = [30, 60, 90, 365].find((w) => w >= max);
  sum.innerHTML = (k ? [["Average sales cycle", days(avg)], ["Median sales cycle", days(med)], ["Longest cycle", days(max)], ["Window that covers every deal", win ? win + " days" : "Over 365 days"], ["Deals counted", k.toLocaleString("en-US")]] : [["Deals counted", "0"], ["Add a deal", "with both dates"]]).map(([t, x]) => `<div><span class="dim">${t}</span><b>${x}</b></div>`).join("");
};
const pop = document.createElement("div");
pop.className = "sc-pop";
pop.setAttribute("role", "dialog");
pop.setAttribute("aria-label", "Choose a date");
pop.hidden = true;
pop.innerHTML = '<div class="cal"></div>';
const cal = pop.firstChild;
let box = null, view = parse(today);
const draw = (focus) => {
  const sel = box.querySelector("input").value;
  const y = view.getUTCFullYear(), m = view.getUTCMonth();
  const first = (new Date(Date.UTC(y, m, 1)).getUTCDay() + 6) % 7;
  const n = new Date(Date.UTC(y, m + 1, 0)).getUTCDate();
  const title = view.toLocaleDateString("en-US", { month: "long", year: "numeric", timeZone: "UTC" });
  let cells = "<span></span>".repeat(first);
  for (let d = 1; d <= n; d++) {
    const s = iso(new Date(Date.UTC(y, m, d)));
    const cls = [s === sel ? "on" : "", s === today ? "today" : ""].join(" ").trim();
    cells += `<button type="button" data-d="${s}"${cls ? ` class="${cls}"` : ""}>${d}</button>`;
  }
  cal.innerHTML = `<div class="cal-head"><button type="button" data-step="-1" aria-label="Previous month">&#8249;</button><b>${title}</b><button type="button" data-step="1" aria-label="Next month">&#8250;</button></div><div class="cal-dow"><span>Mo</span><span>Tu</span><span>We</span><span>Th</span><span>Fr</span><span>Sa</span><span>Su</span></div><div class="cal-grid">${cells}</div>`;
  if (focus) (cal.querySelector(`[data-d="${focus}"]`) || cal.querySelector("[data-d]")).focus();
};
const close = (refocus) => {
  if (!box) return;
  const t = box.querySelector("button");
  t.setAttribute("aria-expanded", "false");
  pop.hidden = true;
  box = null;
  if (refocus) t.focus();
};
const open = (b) => {
  close();
  box = b;
  box.appendChild(pop);
  box.querySelector("button").setAttribute("aria-expanded", "true");
  const v = box.querySelector("input").value || today;
  view = parse(v);
  view.setUTCDate(1);
  pop.hidden = false;
  draw(v);
};
cal.addEventListener("click", (e) => {
  const b = e.target.closest("button");
  if (!b) return;
  e.stopPropagation();
  if (b.dataset.step) { view.setUTCMonth(view.getUTCMonth() + Number(b.dataset.step)); return draw(); }
  const t = box.querySelector("button");
  box.querySelector("input").value = b.dataset.d;
  t.textContent = fmt(b.dataset.d);
  t.classList.remove("empty");
  close(true);
  calc();
});
pop.addEventListener("keydown", (e) => {
  const steps = { ArrowLeft: -1, ArrowRight: 1, ArrowUp: -7, ArrowDown: 7 };
  const at = document.activeElement.dataset.d;
  if (e.key === "Escape") { e.preventDefault(); close(true); }
  else if (at && steps[e.key]) {
    e.preventDefault();
    const next = parse(at);
    next.setUTCDate(next.getUTCDate() + steps[e.key]);
    view = new Date(next);
    view.setUTCDate(1);
    draw(iso(next));
  }
});
document.addEventListener("click", (e) => { if (box && !box.contains(e.target)) close(); });
body.addEventListener("click", (e) => {
  const t = e.target.closest("[data-cal] > button");
  if (t) return box === t.parentElement ? close() : open(t.parentElement);
  const b = e.target.closest("[data-rm]");
  if (b && body.rows.length > 1) { close(); b.closest("tr").remove(); calc(); }
});
document.getElementById("sc-add").addEventListener("click", () => { add("", "", ""); calc(); body.lastElementChild.querySelector("input").focus(); });
document.getElementById("sc-load").addEventListener("click", () => {
  const ok = [];
  let bad = 0;
  for (const line of document.getElementById("sc-paste").value.split(/\r?\n/)) {
    if (ok.length >= 1000) break;
    if (!line.trim()) continue;
    const ds = [...line.matchAll(/(\d{4})[-/.](\d{1,2})[-/.](\d{1,2})/g)].slice(0, 2).map((m) => `${m[1]}-${m[2].padStart(2, "0")}-${m[3].padStart(2, "0")}`);
    if (ds.length === 2 && ds.every((s) => !isNaN(parse(s)) && iso(parse(s)) === s)) ok.push(ds);
    else bad++;
  }
  if (!ok.length) { note.textContent = "No lines with two YYYY-MM-DD dates found."; return; }
  close();
  body.innerHTML = "";
  ok.forEach(([a, b], i) => add("Deal " + (i + 1), a, b));
  note.textContent = `Loaded ${ok.length} deal${ok.length === 1 ? "" : "s"}` + (bad ? `, skipped ${bad} line${bad === 1 ? "" : "s"} without two dates.` : ".");
  calc();
});
f.addEventListener("input", calc);
f.addEventListener("submit", (e) => e.preventDefault());
add("Deal A", "2026-03-02", "2026-04-13");
add("Deal B", "2026-03-16", "2026-04-06");
add("Deal C", "2026-04-01", "2026-06-19");
add("Deal D", "2026-05-04", "2026-05-29");
add("Deal E", "2026-05-20", "2026-08-31");
calc();
