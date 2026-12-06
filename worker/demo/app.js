const tzPick = document.querySelector("[data-tz-auto]");
const browserTz = Intl.DateTimeFormat().resolvedOptions().timeZone;
if (tzPick && browserTz && tzPick.querySelector("input[type=hidden]").value === "UTC") {
  const list = tzPick.querySelector("[role=listbox]");
  let opt = [...list.querySelectorAll("[role=option]")].find((o) => o.dataset.value === browserTz);
  if (!opt) {
    opt = document.createElement("button");
    opt.type = "button";
    opt.setAttribute("role", "option");
    opt.dataset.value = opt.textContent = browserTz;
    list.prepend(opt);
  }
  list.querySelectorAll("[role=option]").forEach((o) => o.setAttribute("aria-selected", String(o === opt)));
  tzPick.querySelector("input[type=hidden]").value = browserTz;
  tzPick.querySelector("[data-label]").textContent = browserTz;
}

for (const select of document.querySelectorAll("[data-select]")) {
  const trigger = select.querySelector("button[aria-haspopup]");
  const menu = select.querySelector(".menu");
  const search = menu.querySelector("input[type=search]");
  const hidden = select.querySelector("input[type=hidden]");
  const label = select.querySelector("[data-label]");
  const options = [...menu.querySelectorAll("[role=option]")];
  const visible = () => options.filter((o) => !o.hidden);
  const chosen = options.find((o) => o.getAttribute("aria-selected") === "true");
  if (chosen) label.textContent = chosen.textContent.trim();
  let active = -1;
  const highlight = (i) => {
    const list = visible();
    if (!list.length) return;
    active = (i + list.length) % list.length;
    options.forEach((o) => o.classList.remove("active"));
    list[active].classList.add("active");
    list[active].scrollIntoView({ block: "nearest" });
  };
  const open = (state) => {
    menu.hidden = !state;
    trigger.setAttribute("aria-expanded", String(state));
    if (!state) return;
    if (search) { search.value = ""; options.forEach((o) => (o.hidden = false)); search.focus(); }
    highlight(Math.max(0, visible().findIndex((o) => o.getAttribute("aria-selected") === "true")));
  };
  const pick = (o) => {
    options.forEach((x) => x.setAttribute("aria-selected", String(x === o)));
    hidden.value = o.dataset.value;
    label.textContent = o.textContent.trim();
    open(false);
    trigger.focus();
  };
  trigger.addEventListener("click", () => open(menu.hidden));
  options.forEach((o) => o.addEventListener("click", () => pick(o)));
  search?.addEventListener("input", () => {
    const q = search.value.toLowerCase();
    options.forEach((o) => (o.hidden = !o.textContent.toLowerCase().includes(q)));
    highlight(0);
  });
  menu.addEventListener("keydown", (e) => {
    if (e.key === "ArrowDown") { e.preventDefault(); highlight(active + 1); }
    else if (e.key === "ArrowUp") { e.preventDefault(); highlight(active - 1); }
    else if (e.key === "Enter") { e.preventDefault(); const o = visible()[active]; if (o) pick(o); }
    else if (e.key === "Escape") { open(false); trigger.focus(); }
  });
  document.addEventListener("click", (e) => { if (!select.contains(e.target)) open(false); });
}

for (const box of document.querySelectorAll("[data-tabs]")) {
  const tabs = [...box.querySelectorAll("[role=tab]")];
  const copy = box.querySelector("[data-copy]");
  const prompt = box.querySelector("[data-copy-prompt]");
  tabs.forEach((tab) => tab.addEventListener("click", () => {
    tabs.forEach((t) => {
      t.setAttribute("aria-selected", String(t === tab));
      document.getElementById(t.getAttribute("aria-controls")).hidden = t !== tab;
    });
    if (copy) copy.textContent = "Copy";
    if (prompt) prompt.textContent = "Copy prompt";
  }));
  prompt?.addEventListener("click", async () => {
    const tab = box.querySelector("[role=tab][aria-selected=true]").textContent;
    const intro = box.dataset.prompt.replace("{tab}", tab);
    await navigator.clipboard.writeText(intro + "\n\n" + box.querySelector("pre:not([hidden])").textContent.trim());
    prompt.textContent = "Copied";
  });
  copy?.addEventListener("click", async () => {
    const lines = box.querySelector("pre:not([hidden])").textContent.split("\n");
    const code = lines.filter((l) => !/^\s*(\/\/|<!--|\s+before|\s+Webflow)/.test(l)).join("\n").trim();
    await navigator.clipboard.writeText(code);
    copy.textContent = "Copied";
  });
}

for (const box of document.querySelectorAll("[data-stack]")) {
  const note = box.querySelector("[data-stack-note]");
  const read = async (picking) => {
    const res = await fetch(box.dataset.stack, { headers: { accept: "application/json" } }).catch(() => null);
    const s = res?.ok ? await res.json() : null;
    if (!s || s.error) return (note.textContent = res?.status === 429 ? "Too many checks. Try again in a minute." : "Couldn't read the live site. Pick your platform below.");
    const tab = s.platform && document.querySelector(`[role=tab][aria-controls="${s.platform}"]`);
    if (picking && tab) tab.click();
    const next = document.querySelector("[data-stack-next]");
    if (next && s.providers[0]) next.href = next.href.split("?")[0] + "?provider=" + s.providers[0];
    note.textContent = s.installed
      ? "The script is on the live page."
      : picking ? (tab ? `Looks like ${tab.textContent}. The script isn't on the live page yet.` : "The script isn't on the live page yet.") : "The script isn't on the live page yet. Publish your change and check again.";
  };
  box.querySelector("[data-stack-check]").addEventListener("click", () => read(false));
  read(true);
}

const poll = document.body.dataset.poll;
if (poll) {
  // On each change, swap every [data-sync] part from a fresh render, keeping open rows, focus and what is on screen.
  const drawer = document.getElementById("drawer");
  const busy = () => drawer?.hidden === false || document.querySelector("dialog[open]");
  const links = () => [...document.querySelectorAll("[data-sync] a[href]")];
  let v = "", fails = 0, last = 0;
  const refresh = async () => {
    const res = await fetch(location.href);
    if (!res.ok) throw res.status;
    const doc = new DOMParser().parseFromString(await res.text(), "text/html");
    const ver = (d) => d.querySelector('script[src^="/assets/app.js"]')?.getAttribute("src");
    if (ver(doc) && ver(doc) !== ver(document)) return location.reload();
    const open = [...document.querySelectorAll("[data-sync] .d3-kids:not([hidden])")].map((el) => el.id);
    const focus = document.activeElement?.closest("[data-sync]") && document.activeElement.getAttribute("href");
    const anchor = links().find((a) => a.closest("[data-sync]").getBoundingClientRect().top < 0 && a.getBoundingClientRect().top >= 0);
    const top = anchor?.getBoundingClientRect().top;
    for (const now of document.querySelectorAll("[data-sync]")) {
      const next = doc.getElementById(now.id);
      if (next?.hasAttribute("data-sync")) now.replaceWith(document.adoptNode(next));
    }
    open.forEach((id) => toggle(id, true));
    for (const all of document.querySelectorAll("[data-sync] [data-expand-all]")) {
      if (cardOf(all).querySelector(".chev[aria-expanded=true]")) all.textContent = "Collapse all";
    }
    if (focus) links().find((a) => a.getAttribute("href") === focus)?.focus({ preventScroll: true });
    const same = anchor && links().find((a) => a.getAttribute("href") === anchor.getAttribute("href"));
    if (same) scrollBy(0, same.getBoundingClientRect().top - top);
  };
  const loop = async () => {
    await new Promise((r) => setTimeout(r, Math.max(0, last + 1000 - Date.now())));
    last = Date.now();
    try {
      const res = await fetch(poll + "?since=" + encodeURIComponent(v));
      if (!res.ok) throw res.status;
      const next = (await res.json()).v;
      if (!busy()) {
        if (v && next != v && document.dispatchEvent(new Event("live", { cancelable: true }))) await refresh();
        v = next;
      }
      fails = 0;
      loop();
    } catch {
      setTimeout(loop, Math.min(60000, 2000 * 2 ** fails++));
    }
  };
  loop();
}

for (const live of document.querySelectorAll("[data-live]")) {
  const check = async () => {
    try {
      const res = await fetch(live.dataset.live, { headers: { accept: "application/json" } });
      const e = res.ok ? await res.json() : null;
      if (!e) return setTimeout(check, 1500);
      live.classList.add("got");
      live.querySelectorAll("[data-waiting]").forEach((el) => (el.hidden = true));
      live.querySelectorAll("[data-got]").forEach((el) => (el.hidden = false));
      live.querySelector("[data-detail]").textContent =
        [e.path, e.country, e.device, e.referrer ? "from " + e.referrer : "direct"].filter(Boolean).join(" · ");
      const online = live.querySelector("[data-online]");
      if (online) online.textContent = `${e.online} visitor${e.online === 1 ? "" : "s"} on the site now`;
      if (online) setTimeout(check, 3000);
    } catch {
      setTimeout(check, 5000);
    }
  };
  check();
}

for (const wrap of document.querySelectorAll("[data-menu]")) {
  const trigger = wrap.querySelector("button");
  const menu = wrap.querySelector(".menu");
  const open = (state) => {
    menu.hidden = !state;
    trigger.setAttribute("aria-expanded", String(state));
    if (state) (menu.querySelector("[aria-current]") || menu.querySelector("a"))?.focus();
  };
  trigger.addEventListener("click", () => open(menu.hidden));
  menu.addEventListener("keydown", (e) => {
    const links = [...menu.querySelectorAll("a")];
    const i = links.indexOf(document.activeElement);
    if (e.key === "ArrowDown") { e.preventDefault(); links[(i + 1) % links.length].focus(); }
    else if (e.key === "ArrowUp") { e.preventDefault(); links[(i - 1 + links.length) % links.length].focus(); }
    else if (e.key === "Escape") { open(false); trigger.focus(); }
  });
  document.addEventListener("click", (e) => { if (!wrap.contains(e.target)) open(false); });
}

for (const pick of document.querySelectorAll("[data-pick]")) {
  pick.addEventListener("click", (e) => {
    e.preventDefault();
    const wrap = pick.closest("[data-menu]");
    wrap.querySelector("input[type=hidden]").value = pick.dataset.pick;
    wrap.querySelector("[data-picked]").textContent = pick.textContent;
    for (const o of wrap.querySelectorAll("[data-pick]")) o.toggleAttribute("aria-current", o === pick);
    wrap.querySelector("button").click();
  });
}

{
  const burger = document.querySelector("[data-burger]");
  const side = document.getElementById("side");
  const scrim = document.querySelector("[data-burger-close]");
  const drawer = (state) => {
    side.classList.toggle("open", state);
    scrim.hidden = !state;
    burger.setAttribute("aria-expanded", String(state));
    if (state) side.querySelector("[aria-current], a")?.focus();
  };
  burger?.addEventListener("click", () => drawer(!side.classList.contains("open")));
  scrim?.addEventListener("click", () => { drawer(false); burger.focus(); });
  side?.addEventListener("click", (e) => { if (e.target.closest(".nav a") && side.classList.contains("open")) drawer(false); });
  side?.addEventListener("keydown", (e) => { if (e.key === "Escape" && side.classList.contains("open") && !e.target.closest(".menu")) { drawer(false); burger.focus(); } });
}

for (const form of document.querySelectorAll("[data-providers]")) {
  form.addEventListener("change", (e) => {
    if (e.target.name !== "provider") return;
    form.querySelectorAll("[data-key-err]").forEach((el) => el.remove());
    form.querySelectorAll("[aria-invalid]").forEach((el) => el.removeAttribute("aria-invalid"));
    for (const panel of form.querySelectorAll("[data-provider]")) {
      const on = panel.dataset.provider === e.target.value;
      panel.hidden = !on;
      panel.querySelectorAll("input").forEach((input) => { input.disabled = !on; });
    }
  });
}

for (const el of document.querySelectorAll("[data-reload]")) {
  setTimeout(() => location.reload(), Number(el.dataset.reload));
}

const drawer = document.getElementById("drawer");
if (drawer) {
  const back = document.querySelector(".drawer-back");
  const body = drawer.querySelector("[data-drawer-body]");
  const pos = drawer.querySelector("[data-drawer-pos]");
  const steps = drawer.querySelectorAll("[data-drawer-step]");
  const rows = () => [...document.querySelectorAll("a[data-drawer]")];
  let current = null;
  const close = () => {
    drawer.hidden = true;
    back.hidden = true;
    current?.classList.remove("sel");
    current?.focus();
    current = null;
  };
  const show = async (row) => {
    const res = await fetch(row.dataset.drawer || row.getAttribute("href"), { headers: { "x-drawer": "1" } });
    if (!res.ok) return (location.href = row.getAttribute("href"));
    body.innerHTML = await res.text();
    current?.classList.remove("sel");
    current = row;
    row.classList.add("sel");
    const list = rows();
    const i = list.indexOf(row);
    const box = row.closest("[data-rows]");
    pos.textContent = box ? `Payment ${Number(box.dataset.offset) + i + 1} of ${box.dataset.total}` : "";
    steps[0].disabled = i <= 0;
    steps[1].disabled = i >= list.length - 1;
    drawer.hidden = false;
    back.hidden = false;
    drawer.querySelector(".drawer-x").focus();
  };
  const step = (n) => {
    const list = rows();
    const next = list[list.indexOf(current) + n];
    if (next) show(next);
  };
  steps.forEach((b) => b.addEventListener("click", () => step(Number(b.dataset.drawerStep))));
  document.addEventListener("click", (e) => {
    if (e.target.closest("[data-drawer-close]")) return close();
    if (e.metaKey || e.ctrlKey || e.shiftKey) return;
    const link = e.target.closest("a[data-drawer]");
    if (!link) return;
    e.preventDefault();
    show(link);
  });
  document.addEventListener("keydown", (e) => {
    if (drawer.hidden) return;
    if (e.key === "Escape") close();
    else if (e.key === "ArrowDown" || e.key === "j") { e.preventDefault(); step(1); }
    else if (e.key === "ArrowUp" || e.key === "k") { e.preventDefault(); step(-1); }
  });
}

const confirmBox = document.getElementById("confirm");
if (confirmBox) {
  let pending = null;
  const ok = confirmBox.querySelector("[data-confirm-ok]");
  const okLabel = ok.textContent;
  for (const form of document.querySelectorAll("form[data-confirm]")) {
    form.addEventListener("submit", (e) => {
      e.preventDefault();
      pending = form;
      confirmBox.querySelector("[data-confirm-text]").textContent = form.dataset.confirm;
      ok.textContent = form.dataset.confirmOk || okLabel;
      confirmBox.showModal();
    });
  }
  confirmBox.querySelector("[data-confirm-cancel]").addEventListener("click", () => confirmBox.close());
  ok.addEventListener("click", () => { confirmBox.close(); pending?.submit(); });
}

document.querySelector("[data-print]")?.addEventListener("click", () => window.print());

for (const input of document.querySelectorAll("input[data-swatch]")) {
  const swatch = document.getElementById(input.dataset.swatch);
  input.addEventListener("input", () => {
    if (/^#[0-9a-f]{6}$/i.test(input.value.trim())) swatch.style.background = input.value.trim();
  });
}

for (const btn of document.querySelectorAll("[data-copy-text]")) {
  const label = btn.innerHTML;
  btn.addEventListener("click", async (e) => {
    e.preventDefault();
    await navigator.clipboard.writeText(btn.dataset.copyText);
    btn.textContent = btn.querySelector("svg") ? "✓" : "Copied";
    setTimeout(() => { btn.innerHTML = label; }, 1500);
  });
}

for (const pop of document.querySelectorAll("[data-pop]")) {
  const toggle = pop.querySelector("[data-pop-toggle]");
  const panel = pop.querySelector("form, [data-pop-panel]");
  if (!panel) continue;
  const open = (state) => {
    panel.hidden = !state;
    toggle.setAttribute("aria-expanded", String(state));
    if (state) panel.querySelector("input:not([type=hidden]), button")?.focus();
  };
  toggle.addEventListener("click", () => open(panel.hidden));
  pop.querySelector("[data-pop-close]")?.addEventListener("click", () => { open(false); toggle.focus(); });
  panel.addEventListener("keydown", (e) => {
    if (e.key === "Escape" && !e.target.closest("[data-select] .menu")) { open(false); toggle.focus(); }
  });
  document.addEventListener("click", (e) => { if (!pop.contains(e.target)) open(false); });
}

for (const pop of document.querySelectorAll("[data-fpop]")) {
  pop.addEventListener("click", (e) => {
    const f = e.target.closest("[data-fpane]");
    if (!f) return;
    for (const b of pop.querySelectorAll("[data-fpane]")) {
      b.classList.toggle("on", b === f);
      document.getElementById(b.dataset.fpane).hidden = b !== f;
    }
    document.getElementById(f.dataset.fpane).querySelector("input").focus();
  });
  pop.addEventListener("input", (e) => {
    const q = e.target.value.toLowerCase();
    for (const o of e.target.parentElement.querySelectorAll(".opt")) o.hidden = !o.textContent.toLowerCase().includes(q);
  });
}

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
    more.closest("[data-card]").classList.add("all");
    return more.remove();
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
