const $ = (id) => document.getElementById(id);
const f = $("llms"), paste = $("paste"), secs = $("llms-secs"), out = $("llms-out"), issues = $("llms-issues"), msg = $("llms-status"), note = $("llms-note"), copy = $("llms-copy"), dl = $("llms-dl"), ex = $("llms-ex");
const EXAMPLE = { name: "Example Shop", summary: "Example Shop sells refillable pens to small offices.", secs: [
  ["Shop", [["Pens", "https://example.com/pens", "every pen, with sizes and refill types"], ["Shipping and returns", "https://example.com/shipping", "delivery areas and how to return an order"]]],
  ["Optional", [["Our story", "https://example.com/about", ""]]],
] };
const line = (s) => s.replace(/\s+/g, " ").trim();
const tidyUrl = (s) => {
  try { const u = new URL(s.trim()); return /^https?:\/\//i.test(s.trim()) && u.hostname ? u.href.replace(/\(/g, "%28").replace(/\)/g, "%29") : ""; } catch { return ""; }
};
const guess = (href) => {
  const u = new URL(href), last = u.pathname.split("/").filter(Boolean).pop();
  if (!last) return u.hostname;
  let s = last;
  try { s = decodeURIComponent(last); } catch {}
  s = line(s.replace(/\.(html?|md|php|aspx?|txt)$/i, "").replace(/[-_+]+/g, " "));
  return s ? s[0].toUpperCase() + s.slice(1) : u.hostname;
};
const buttons = (kind) => `<div style="display: flex; flex-wrap: wrap; gap: 8px; grid-column: 1 / -1">${[["up", "Move up"], ["down", "Move down"], ["del", "Remove"]].map(([a, t]) => `<button class="btn sm light" type="button" data-act="${a}" aria-label="${t} ${kind}">${t}</button>`).join("")}</div>`;
const addLink = (sec, [title, url, desc] = ["", "", ""]) => {
  const el = document.createElement("div");
  el.className = "tool-form";
  el.dataset.link = "";
  el.setAttribute("role", "group");
  el.style.cssText = "padding-top: 14px; border-top: 1px solid var(--rule-2)";
  el.innerHTML = `<label>Title<input data-k="title" placeholder="Pens"></label><label>URL<input data-k="url" inputmode="url" spellcheck="false" placeholder="https://example.com/pens"></label><label class="wide">Description<input data-k="desc" placeholder="optional"></label>${buttons("link")}`;
  [["title", title], ["url", url], ["desc", desc]].forEach(([k, v]) => (el.querySelector(`[data-k="${k}"]`).value = v));
  sec.querySelector("[data-links]").append(el);
  return el;
};
const addSec = (name = "", links = [undefined]) => {
  const el = document.createElement("div");
  el.dataset.sec = "";
  el.setAttribute("role", "group");
  el.style.cssText = "display: flex; flex-direction: column; gap: 14px; padding: 16px 18px; border: 1px solid var(--rule); border-radius: 14px; background: var(--paper)";
  el.innerHTML = `<div class="tool-form"><label class="wide">Section name<input data-k="sec" placeholder="Docs"></label>${buttons("section")}</div><div data-links style="display: flex; flex-direction: column; gap: 14px"></div><div><button class="btn sm" type="button" data-act="add">Add link</button></div>`;
  el.querySelector('[data-k="sec"]').value = name;
  links.forEach((l) => addLink(el, l));
  secs.append(el);
  return el;
};
const val = (el, k) => line(el.querySelector(`[data-k="${k}"]`).value);
const linksOf = (sec) => [...sec.querySelectorAll("[data-link]")];
const blank = () => ![...f.querySelectorAll("input"), ...secs.querySelectorAll("input")].some((i) => i.value.trim());
const isExample = () => f.site.value === EXAMPLE.name && f.summary.value === EXAMPLE.summary && JSON.stringify([...secs.children].map((s) => [val(s, "sec"), linksOf(s).map((l) => [val(l, "title"), val(l, "url"), val(l, "desc")])])) === JSON.stringify(EXAMPLE.secs);
let text = "";
const run = () => {
  const bad = [], name = line(f.site.value), summary = line(f.summary.value), used = new Set(), blocks = [];
  let count = 0;
  [...secs.children].forEach((sec, i) => {
    const title = val(sec, "sec"), label = title ? `Section "${title}"` : `Section ${i + 1}`, items = [];
    sec.setAttribute("aria-label", label);
    linksOf(sec).forEach((l, j) => {
      l.setAttribute("aria-label", `${label}, link ${j + 1}`);
      const t = val(l, "title"), raw = val(l, "url"), d = val(l, "desc"), at = `${label}, link ${j + 1}`, box = l.querySelector('[data-k="url"]');
      box.removeAttribute("aria-invalid");
      if (!t && !raw && !d) return;
      const url = tidyUrl(raw);
      if (!url) { box.setAttribute("aria-invalid", "true"); bad.push(`${at}: ${raw ? "that is not a full URL, so it is left out. Start it with https://" : "add a URL. It is left out until then."}`); return; }
      if (used.has(url)) bad.push(`${at}: this URL is in the file more than once.`);
      used.add(url);
      if (!t) bad.push(`${at}: no title, so one is guessed from the URL.`);
      items.push(`- [${(t || guess(url)).replace(/[\\[\]]/g, "\\$&")}](${url})${d ? `: ${d}` : ""}`);
    });
    if (!items.length) { if (title) bad.push(`${label} has no links to list, so it is left out.`); return; }
    if (!title) { bad.push(`${label} has no name, so its links are left out.`); return; }
    if (title.toLowerCase() === "optional" && i < secs.children.length - 1) bad.push("Move the Optional section to the end: it holds links that can be skipped.");
    count += items.length;
    blocks.push(`## ${title}\n\n${items.join("\n")}`);
  });
  if (!summary && name) bad.push("No summary yet. It is optional, but it tells a reader what the site is.");
  text = name ? [`# ${name}`].concat(summary ? `> ${summary}` : [], blocks).join("\n\n") + "\n" : "";
  out.textContent = text || "Your file appears here.";
  issues.hidden = !bad.length;
  issues.style.display = bad.length ? "" : "none";
  issues.replaceChildren(...bad.map((b) => { const li = document.createElement("li"); li.textContent = b; return li; }));
  msg.textContent = text ? `${blocks.length} section${blocks.length === 1 ? "" : "s"}, ${count} link${count === 1 ? "" : "s"}.${bad.length ? " See the notes above the file." : ""}` : "Enter a site name to build the file.";
  copy.disabled = dl.disabled = !text;
  ex.textContent = isExample() ? "Clear the example" : "Fill in the example";
  ex.hidden = !isExample() && !blank();
  ex.style.display = ex.hidden ? "none" : "";
};
const say = (s) => (note.textContent = s);
document.querySelector(".tool").addEventListener("input", run);
f.addEventListener("submit", (e) => e.preventDefault());
secs.addEventListener("click", (e) => {
  const b = e.target.closest("[data-act]");
  if (!b) return;
  const act = b.dataset.act, sec = b.closest("[data-sec]"), el = b.closest("[data-link]") || sec, kind = el === sec ? "Section" : "Link";
  if (act === "add") { addLink(sec).querySelector("input").focus(); say("Link added."); }
  else if (act === "del") {
    const next = el.nextElementSibling || el.previousElementSibling;
    el.remove();
    (next ? next.querySelector('[data-act="del"]') : kind === "Link" ? sec.querySelector('[data-act="add"]') : $("add-sec")).focus();
    say(`${kind} removed.`);
  } else {
    const to = act === "up" ? el.previousElementSibling : el.nextElementSibling;
    if (!to) return say(`${kind} is already ${act === "up" ? "first" : "last"}.`);
    act === "up" ? to.before(el) : to.after(el);
    b.focus();
    say(`${kind} moved ${act}.`);
  }
  run();
});
$("add-sec").addEventListener("click", () => { addSec().querySelector("input").focus(); say("Section added."); run(); });
ex.addEventListener("click", () => {
  const clear = isExample();
  secs.replaceChildren();
  f.site.value = clear ? "" : EXAMPLE.name;
  f.summary.value = clear ? "" : EXAMPLE.summary;
  if (clear) addSec(); else EXAMPLE.secs.forEach(([n, l]) => addSec(n, l));
  say(clear ? "Example cleared." : "Example filled in. It is made up: clear it before you enter your own site.");
  run();
});
paste.addEventListener("submit", (e) => {
  e.preventDefault();
  const name = line(paste.sec.value) || "Pages", rows = paste.urls.value.split(/\r?\n/).map((l) => l.trim().replace(/^[-*]\s+/, "")).filter(Boolean);
  if (!rows.length) return say("Paste at least one URL.");
  const have = new Set([...secs.querySelectorAll('[data-k="url"]')].map((i) => tidyUrl(i.value)).filter(Boolean)), wrong = [], fresh = [];
  let dup = 0;
  for (const r of rows) {
    const url = tidyUrl(r);
    if (!url || /\s/.test(r)) wrong.push(r);
    else if (have.has(url)) dup++;
    else { have.add(url); fresh.push(url); }
  }
  if (fresh.length) {
    const same = [...secs.children].find((s) => val(s, "sec").toLowerCase() === name.toLowerCase());
    const empty = [...secs.children].find((s) => ![...s.querySelectorAll("input")].some((i) => i.value.trim()));
    const sec = same || empty || addSec("", []);
    linksOf(sec).forEach((l) => { if (![...l.querySelectorAll("input")].some((i) => i.value.trim())) l.remove(); });
    if (!same) sec.querySelector('[data-k="sec"]').value = name;
    fresh.forEach((u) => addLink(sec, [guess(u), u, ""]));
  }
  paste.urls.value = wrong.join("\n");
  const parts = [`${fresh.length} URL${fresh.length === 1 ? "" : "s"} added.`];
  if (dup) parts.push(`${dup} already in the list.`);
  if (wrong.length) parts.push(`${wrong.length} left in the box: each line must be one full URL starting with https://`);
  say(parts.join(" "));
  run();
});
copy.addEventListener("click", async () => {
  try { await navigator.clipboard.writeText(text); copy.textContent = "Copied"; } catch { copy.textContent = "Press Ctrl+C"; getSelection().selectAllChildren(out); }
  setTimeout(() => (copy.textContent = "Copy"), 1500);
});
dl.addEventListener("click", () => {
  const a = document.createElement("a");
  a.href = "data:text/plain;charset=utf-8," + encodeURIComponent(text);
  a.download = "llms.txt";
  a.click();
});
addSec();
run();
