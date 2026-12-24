const nv = document.querySelector("[data-nv]");
if (nv?.querySelector("form")) {
  const form = nv.querySelector("form");
  const rules = nv.querySelector("[data-rules]");
  const match = nv.querySelector("[data-match]");
  let asked = 0;
  const fill = (row) => {
    const menu = row.querySelector("[data-nvsel=value] .nv-menu");
    const vals = nv.querySelector(`[data-vals="${row.dataset.k}"]`);
    const search = Object.assign(document.createElement("input"), { type: "search", placeholder: "Search" });
    search.setAttribute("aria-label", "Search values");
    menu.replaceChildren(...(vals ? [search, ...[...vals.children].map((b) => b.cloneNode(true))] : []));
  };
  const shut = (except) => {
    for (const m of nv.querySelectorAll(".nv-menu")) {
      m.hidden = m !== except;
      m.previousElementSibling.setAttribute("aria-expanded", String(!m.hidden));
    }
  };
  const sync = async () => {
    const rows = [...rules.children];
    rows.forEach((r, i) => (r.querySelector(".join").innerHTML = i ? "<b>and</b>" : "Where"));
    form.querySelectorAll("[data-rule-input]").forEach((i) => i.remove());
    const q = new URLSearchParams();
    for (const i of form.querySelectorAll("input[type=hidden]:not([name=team])")) q.set(i.name, i.value);
    let n = 0;
    for (const r of rows.filter((r) => r.dataset.k && r.dataset.v)) {
      n++;
      const v = (r.dataset.not ? "!" : "") + r.dataset.v;
      q.set(r.dataset.k, v);
      const i = Object.assign(document.createElement("input"), { type: "hidden", name: r.dataset.k, value: v });
      i.dataset.ruleInput = "";
      form.append(i);
    }
    const mine = ++asked;
    if (!n) return (match.textContent = "Add a rule to see who matches.");
    const res = await fetch(`${nv.dataset.preview}?${q}`);
    if (!res.ok || mine !== asked) return;
    const d = await res.json();
    const b = (t) => Object.assign(document.createElement("b"), { textContent: t });
    match.replaceChildren(b(d.customers), ` match ${d.when}, worth `, b(d.revenue), d.share ? ` (${d.share}).` : ".");
  };
  const add = () => {
    rules.append(nv.querySelector("template[data-rule]").content.cloneNode(true));
    sync();
  };
  [...rules.children].forEach(fill);
  for (const b of document.querySelectorAll('[data-open="nv"]')) b.addEventListener("click", () => (rules.children.length ? sync() : add()));
  nv.addEventListener("click", (e) => {
    if (e.target === nv) return nv.close();
    if (e.target.closest("[data-add-rule]")) return add();
    const op = e.target.closest("[data-op]");
    if (op) {
      const row = op.closest(".rule");
      if (!row.dataset.k || /^(visit|spent_)/.test(row.dataset.k)) return;
      if (row.dataset.not) delete row.dataset.not;
      else row.dataset.not = "1";
      op.textContent = row.dataset.not ? "is not" : "is";
      return sync();
    }
    const x = e.target.closest(".rule .x");
    if (x) { x.closest(".rule").remove(); return sync(); }
    const opt = e.target.closest(".nv-menu [data-v]");
    if (opt) {
      const sel = opt.closest("[data-nvsel]");
      const row = sel.closest(".rule");
      sel.querySelector(".sel").textContent = opt.textContent;
      if (sel.dataset.nvsel === "field") {
        row.dataset.k = opt.dataset.v;
        row.dataset.v = "";
        delete row.dataset.not;
        row.querySelector("[data-op]").textContent = "is";
        row.querySelector("[data-nvsel=value] .sel").textContent = "Pick a value";
        fill(row);
      } else row.dataset.v = opt.dataset.v;
      shut(null);
      return sync();
    }
    if (e.target.closest(".nv-menu")) return;
    const t = e.target.closest(".nv-sel > .sel");
    const menu = t?.nextElementSibling;
    shut(menu?.hidden ? menu : null);
    if (menu && !menu.hidden) menu.querySelector("input, [data-v]")?.focus();
  });
  nv.addEventListener("input", (e) => {
    if (!e.target.closest(".nv-menu")) return;
    const q = e.target.value.toLowerCase();
    for (const o of e.target.parentElement.querySelectorAll("[data-v]")) o.hidden = !o.textContent.toLowerCase().includes(q);
  });
  form.addEventListener("submit", (e) => {
    if (form.querySelector("[data-rule-input]")) return;
    e.preventDefault();
    match.textContent = "Add at least one rule with a value.";
  });
}

const noteForm = document.querySelector("[data-note-form]");
if (noteForm) {
  const text = document.querySelector("[data-note-text]");
  const edit = (on) => {
    noteForm.hidden = !on;
    text.hidden = on;
    if (!on) return;
    noteForm.scrollIntoView({ block: "center", behavior: "smooth" });
    noteForm.querySelector("textarea").focus({ preventScroll: true });
  };
  document.querySelectorAll("[data-note-edit]").forEach((b) => b.addEventListener("click", () => edit(true)));
  text.addEventListener("click", () => edit(true));
  noteForm.querySelector("[data-note-cancel]").addEventListener("click", () => edit(false));
}

function cardOf(el) {
  return el.closest("[data-card]") ?? el.closest(".d3-box").querySelector("[data-card]:not([hidden])");
}
const toggle = (id, open) => {
  const el = document.getElementById(id);
  if (!el) return;
  el.hidden = !(open ?? el.hidden);
  for (const b of document.querySelectorAll(`[data-toggle="${id}"]`)) b.setAttribute("aria-expanded", String(!el.hidden));
};
// Switches a card's rows between revenue and visitors, keeping nested rows under their row.
const sortRows = (panel) => {
  const byVisitors = panel.classList.toggle("byv");
  const size = (row) => parseFloat(row.style.getPropertyValue(byVisitors ? "--v" : "--r"));
  const foot = panel.querySelector(".d3-foot");
  const rows = [...panel.querySelectorAll(":scope > .d3-br:not(.th)")].map((row) => [row, row.nextElementSibling?.matches(".d3-kids") ? row.nextElementSibling : null]);
  rows.sort((a, b) => size(b[0]) - size(a[0])).forEach(([row, kids], i) => {
    row.classList.toggle("more", i >= 9);
    foot.before(row);
    if (kids) foot.before(kids);
  });
  const button = panel.querySelector("[data-sort]");
  button.firstElementChild.textContent = byVisitors ? "Visitors" : "Revenue";
  button.setAttribute("aria-label", byVisitors ? "Sorted by visitors. Sort by revenue" : "Sorted by revenue. Sort by visitors");
};
const showColumns = (card) => {
  const full = card.classList.toggle("full");
  card.querySelector("[data-full]").textContent = full ? "Show fewer columns" : "Show all columns";
};
document.addEventListener("click", (e) => {
  const sort = e.target.closest("[data-sort]");
  if (sort) sortRows(sort.closest("[data-card]"));
  const full = e.target.closest("[data-full]");
  if (full) showColumns(full.closest(".d3-box"));
});
document.addEventListener("click", (e) => {
  const card = e.target.closest("a[data-metric]");
  if (!card || e.metaKey || e.ctrlKey || e.shiftKey) return;
  e.preventDefault();
  for (const c of document.querySelectorAll("a[data-metric]")) c.toggleAttribute("aria-current", c === card);
  let title = "";
  for (const p of document.querySelectorAll("[data-metric-panel]")) {
    p.hidden = p.dataset.metricPanel !== card.dataset.metric;
    if (!p.hidden) title = p.dataset.title;
  }
  const trend = document.getElementById("chart-p0");
  trend.dataset.title = title;
  const tab = document.querySelector('a[data-tab="chart-p0"]');
  if (tab.classList.contains("on")) tab.closest("[data-key]").querySelector("h2").textContent = title;
  else tab.click();
  for (const a of document.querySelectorAll("a[href]")) {
    const u = new URL(a.href);
    if (u.pathname !== location.pathname || a.dataset.metric) continue;
    u.searchParams.set("metric", card.dataset.metric);
    a.setAttribute("href", u.pathname + u.search + u.hash);
  }
  const next = new URL(card.href);
  history.replaceState(null, "", next.pathname + next.search);
});
document.addEventListener("click", (e) => {
  const dots = e.target.closest("[data-dots]");
  for (const b of document.querySelectorAll("[data-dots][aria-expanded=true]")) {
    if (b !== dots) b.setAttribute("aria-expanded", "false"), (b.nextElementSibling.hidden = true);
  }
  if (dots) {
    const menu = dots.nextElementSibling;
    menu.hidden = !menu.hidden;
    dots.setAttribute("aria-expanded", String(!menu.hidden));
    return;
  }
  const tab = e.target.closest("a[data-tab]");
  if (tab && !(e.metaKey || e.ctrlKey || e.shiftKey)) {
    e.preventDefault();
    for (const t of tab.parentElement.querySelectorAll("a[data-tab]")) {
      const on = t === tab;
      t.classList.toggle("on", on);
      on ? t.setAttribute("aria-current", "true") : t.removeAttribute("aria-current");
      const panel = document.getElementById(t.dataset.tab);
      panel.hidden = !on;
      for (const i of document.querySelectorAll(`[data-info="${t.dataset.tab}"]`)) i.hidden = !on;
      if (on && panel.dataset.title) tab.closest("[data-key]").querySelector("h2").textContent = panel.dataset.title;
    }
    const next = new URL(tab.href);
    const key = tab.closest("[data-key]")?.dataset.key ?? tab.closest("[id]").id;
    const value = next.searchParams.get(key);
    for (const a of document.querySelectorAll("a[href]")) {
      const u = new URL(a.href);
      if (u.pathname !== location.pathname || a === tab || a.dataset.tab?.startsWith(key + "-")) continue;
      value ? u.searchParams.set(key, value) : u.searchParams.delete(key);
      a.setAttribute("href", u.pathname + u.search + u.hash);
    }
    history.replaceState(null, "", next.pathname + next.search);
    return;
  }
  const b = e.target.closest("[data-toggle]");
  if (b) return toggle(b.dataset.toggle);
  const more = e.target.closest("[data-show-all]");
  if (more) {
    const card = more.closest("[data-card]");
    card.classList.add("all");
    more.remove();
    const row = card.querySelector(".more");
    if (row) row.tabIndex = -1;
    return row?.focus();
  }
  const all = e.target.closest("[data-expand-all]");
  if (!all) return;
  const ids = [...cardOf(all).querySelectorAll(".chev[data-toggle]")].map((c) => c.dataset.toggle);
  const open = ids.some((id) => document.getElementById(id).hidden);
  ids.forEach((id) => toggle(id, open));
  all.textContent = open ? "Collapse all" : "Expand all";
});

for (const box of document.querySelectorAll("[data-day]")) {
  const trigger = box.querySelector("button");
  const menu = box.querySelector(".menu");
  const cal = menu.querySelector(".cal");
  const hidden = box.querySelector("input[type=hidden]");
  const label = box.querySelector("[data-label]");
  const iso = (d) => d.toISOString().slice(0, 10);
  const parse = (s) => new Date(s + "T00:00:00Z");
  const fmt = (s) => parse(s).toLocaleDateString(undefined, { month: "short", day: "numeric", year: "numeric", timeZone: "UTC" });
  const today = hidden.value;
  let view = parse(today);
  view.setUTCDate(1);
  label.textContent = fmt(today);
  const draw = (focus) => {
    const y = view.getUTCFullYear(), m = view.getUTCMonth();
    const first = (new Date(Date.UTC(y, m, 1)).getUTCDay() + 6) % 7;
    const days = new Date(Date.UTC(y, m + 1, 0)).getUTCDate();
    const title = view.toLocaleDateString(undefined, { month: "long", year: "numeric", timeZone: "UTC" });
    let cells = "<span></span>".repeat(first);
    for (let d = 1; d <= days; d++) {
      const s = iso(new Date(Date.UTC(y, m, d)));
      const cls = [s === hidden.value ? "on" : "", s === today ? "today" : ""].join(" ").trim();
      cells += `<button type="button" data-d="${s}"${cls ? ` class="${cls}"` : ""}>${d}</button>`;
    }
    cal.innerHTML = `<div class="cal-head"><button type="button" data-step="-1" aria-label="Previous month">&#8249;</button><b>${title}</b><button type="button" data-step="1" aria-label="Next month">&#8250;</button></div><div class="cal-dow"><span>Mo</span><span>Tu</span><span>We</span><span>Th</span><span>Fr</span><span>Sa</span><span>Su</span></div><div class="cal-grid">${cells}</div>`;
    if (focus) cal.querySelector(`[data-d="${focus}"]`)?.focus();
  };
  const open = (state) => {
    menu.hidden = !state;
    trigger.setAttribute("aria-expanded", String(state));
    if (!state) return;
    view = parse(hidden.value);
    view.setUTCDate(1);
    draw(hidden.value);
  };
  trigger.addEventListener("click", () => open(menu.hidden));
  cal.addEventListener("click", (e) => {
    const b = e.target.closest("button");
    if (!b) return;
    e.stopPropagation();
    if (b.dataset.step) {
      view.setUTCMonth(view.getUTCMonth() + Number(b.dataset.step));
      draw();
      return;
    }
    hidden.value = b.dataset.d;
    label.textContent = fmt(b.dataset.d);
    open(false);
    trigger.focus();
  });
  menu.addEventListener("keydown", (e) => {
    const steps = { ArrowLeft: -1, ArrowRight: 1, ArrowUp: -7, ArrowDown: 7 };
    const at = document.activeElement.dataset.d;
    if (e.key === "Escape") { open(false); trigger.focus(); }
    else if (at && steps[e.key]) {
      e.preventDefault();
      const next = parse(at);
      next.setUTCDate(next.getUTCDate() + steps[e.key]);
      view = new Date(next);
      view.setUTCDate(1);
      draw(iso(next));
    }
  });
  document.addEventListener("click", (e) => { if (!box.contains(e.target)) open(false); });
}

for (const form of document.querySelectorAll("[data-cal]")) {
  const [from, to] = form.querySelectorAll("input[type=date]");
  const max = from.max;
  const iso = (d) => d.toISOString().slice(0, 10);
  const parse = (s) => new Date(s + "T00:00:00Z");
  const fmt = (s) => parse(s).toLocaleDateString(undefined, { month: "short", day: "numeric", timeZone: "UTC" });
  let start = from.value, end = to.value;
  let view = parse(end || max);
  view.setUTCDate(1);
  for (const l of form.querySelectorAll("label")) l.hidden = true;
  const cal = document.createElement("div");
  cal.className = "cal";
  form.insertBefore(cal, form.querySelector("button[type=submit]"));
  const draw = () => {
    const y = view.getUTCFullYear(), m = view.getUTCMonth();
    const first = (new Date(Date.UTC(y, m, 1)).getUTCDay() + 6) % 7;
    const days = new Date(Date.UTC(y, m + 1, 0)).getUTCDate();
    const title = view.toLocaleDateString(undefined, { month: "long", year: "numeric", timeZone: "UTC" });
    let cells = "";
    for (let i = 0; i < first; i++) cells += "<span></span>";
    for (let d = 1; d <= days; d++) {
      const s = iso(new Date(Date.UTC(y, m, d)));
      const cls = [s === start || s === end ? "on" : "", start && end && s > start && s < end ? "in" : "", s === max ? "today" : ""].join(" ").trim();
      cells += `<button type="button" data-d="${s}"${cls ? ` class="${cls}"` : ""}${s > max ? " disabled" : ""}>${d}</button>`;
    }
    const n = start && end ? Math.round((parse(end) - parse(start)) / 864e5) + 1 : 0;
    cal.innerHTML = `<div class="cal-head"><button type="button" data-step="-1" aria-label="Previous month">&#8249;</button><b>${title}</b><button type="button" data-step="1" aria-label="Next month"${iso(new Date(Date.UTC(y, m + 1, 1))) > max ? " disabled" : ""}>&#8250;</button></div><div class="cal-dow"><span>Mo</span><span>Tu</span><span>We</span><span>Th</span><span>Fr</span><span>Sa</span><span>Su</span></div><div class="cal-grid">${cells}</div><p class="cal-sum">${start && end ? `${fmt(start)} – ${fmt(end)} · ${n} day${n === 1 ? "" : "s"}` : start ? `${fmt(start)} – pick an end date` : "Pick a start date"}</p>`;
    form.querySelector("button[type=submit]").disabled = !(start && end);
  };
  cal.addEventListener("click", (e) => {
    const b = e.target.closest("button");
    if (!b) return;
    e.stopPropagation();
    if (b.dataset.step) view.setUTCMonth(view.getUTCMonth() + Number(b.dataset.step));
    else if (!start || end) { start = b.dataset.d; end = ""; }
    else if (b.dataset.d < start) { end = start; start = b.dataset.d; }
    else end = b.dataset.d;
    from.value = start; to.value = end;
    draw();
  });
  draw();
}

document.addEventListener("click", (e) => {
  const btn = e.target.closest("[data-open]");
  if (btn) document.getElementById(btn.dataset.open).showModal();
  e.target.closest("dialog [data-close]")?.closest("dialog").close();
});
document.addEventListener("change", (e) => {
  const dlg = e.target.closest("dialog");
  const other = dlg?.querySelector(".d3-other");
  if (other) other.hidden = dlg.querySelector("[name=place]:checked")?.value !== "other";
});

for (const list of document.querySelectorAll("[data-qlist]")) {
  const rows = list.querySelector("[data-qrows]");
  const add = list.querySelector("[data-qadd]");
  const count = list.querySelector("[data-qcount]");
  const sync = () => {
    const all = [...rows.children];
    count.textContent = `${all.length} of 20`;
    add.hidden = all.length >= 20;
    all.forEach((r, i) => r.querySelector("input").setAttribute("aria-label", `Question ${i + 1}`));
  };
  list.addEventListener("click", (e) => {
    const x = e.target.closest("[data-qremove]");
    if (x) {
      x.parentElement.remove();
      return sync();
    }
    if (!e.target.closest("[data-qadd]")) return;
    rows.append(list.querySelector("[data-qnew]").content.cloneNode(true));
    sync();
    rows.lastElementChild.querySelector("input").focus();
  });
  sync();
}

for (const b of document.querySelectorAll("[data-ai-test]")) {
  b.addEventListener("click", async () => {
    const note = b.parentElement.querySelector("[data-ai-note]");
    const res = await fetch(b.dataset.aiTest, { method: "POST" });
    note.textContent = res.ok ? "Test sent. ChatGPT-User now shows on the AI card of your dashboard." : "The test did not go through.";
  });
}

for (const form of document.querySelectorAll("form[data-autosubmit]")) {
  form.addEventListener("change", () => form.submit());
}

for (const b of document.querySelectorAll("[data-png]")) {
  b.addEventListener("click", async () => {
    const img = new Image();
    img.src = URL.createObjectURL(await (await fetch(b.dataset.png)).blob());
    await img.decode();
    const canvas = document.createElement("canvas");
    canvas.width = 2400;
    canvas.height = 1260;
    canvas.getContext("2d").drawImage(img, 0, 0, 2400, 1260);
    URL.revokeObjectURL(img.src);
    const a = document.createElement("a");
    a.href = canvas.toDataURL("image/png");
    a.download = b.dataset.file;
    a.click();
  });
}
