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
    const tab = box.querySelector("[role=tab][aria-selected=true]")?.textContent ?? "";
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
    const views = [...document.querySelectorAll("[data-sync] .full[id], [data-sync] .byv[id]:not(.norev)")].map((el) => [el.id, el.classList.contains("full")]);
    const focus = document.activeElement?.closest("[data-sync]") && document.activeElement.getAttribute("href");
    const anchor = links().find((a) => a.closest("[data-sync]").getBoundingClientRect().top < 0 && a.getBoundingClientRect().top >= 0);
    const top = anchor?.getBoundingClientRect().top;
    for (const now of document.querySelectorAll("[data-sync]")) {
      const next = doc.getElementById(now.id);
      if (next?.hasAttribute("data-sync")) now.replaceWith(document.adoptNode(next));
    }
    for (const [id, full] of views) {
      const el = document.getElementById(id);
      if (el) full ? showColumns(el) : sortRows(el);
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


for (const form of document.querySelectorAll("form[data-dirty]")) {
  const save = form.querySelector("[type=submit]:not([formaction])");
  const state = () => new URLSearchParams(new FormData(form)).toString();
  const start = state();
  const check = () => (save.disabled = state() === start);
  for (const e of ["input", "click", "keyup"]) form.addEventListener(e, () => setTimeout(check));
  addEventListener("pageshow", check);
  check();
}

const spy = document.querySelector("[data-spy]");
if (spy) {
  const links = [...spy.querySelectorAll("a")];
  const parts = links.map((a) => document.querySelector(a.getAttribute("href")));
  let held = 0;
  const mark = (on) => {
    for (const a of links) a.toggleAttribute("aria-current", a === on);
    spy.scrollTo({ left: on.offsetLeft - 40 });
  };
  const read = () => {
    if (Date.now() < held) return;
    const end = innerHeight + scrollY >= document.documentElement.scrollHeight - 2;
    const at = end ? links.length - 1 : parts.findLastIndex((p) => p.getBoundingClientRect().top < 120);
    mark(links[Math.max(0, at)]);
  };
  spy.addEventListener("click", (e) => {
    const a = e.target.closest("a");
    if (a) (held = Date.now() + 500), mark(a);
  });
  addEventListener("scroll", read, { passive: true });
  read();
}
