const f = document.getElementById("inf"), out = document.getElementById("inf-out"), msg = document.getElementById("inf-msg"), issues = document.getElementById("inf-issues"), chan = document.getElementById("inf-channel"), all = document.getElementById("inf-all"), csv = document.getElementById("inf-csv"), plat = document.getElementById("plat");
const KEYS = ["utm_source", "utm_medium", "utm_campaign", "utm_term", "utm_content"];
const clean = (s) => s.normalize("NFKD").replace(/[\u0300-\u036f\u20d0-\u20ff\ufe00-\ufe0f]/g, "").normalize("NFC").toLowerCase().replace(/['\u2019]/g, "").replace(/[^\p{L}\p{N}\p{M}]+/gu, "-").replace(/^-+|-+$/g, "");
const cell = (s) => (/[",\r\n]/.test(s) ? `"${s.replace(/"/g, '""')}"` : s);
const copy = async (b, text, label) => { try { await navigator.clipboard.writeText(text); b.textContent = "Copied"; } catch { b.textContent = "Copy blocked"; } setTimeout(() => (b.textContent = label), 1500); };
let links = [];
const build = () => {
  let base;
  try { base = new URL(f.url.value.trim()); if (!/^https?:$/.test(base.protocol)) base = null; } catch { base = null; }
  const name = plat.querySelector("span").textContent, channel = document.querySelector("#plat-menu [aria-selected=true]").dataset.channel;
  const camp = clean(f.campaign.value), raw = f.names.value.trim(), seen = new Map(), bad = [];
  links = [];
  if (!camp) bad.push(f.campaign.value.trim() ? "The campaign name has no letters or numbers, so each link uses the creator name only." : "No campaign name, so each link uses the creator name only.");
  const notes = bad.length;
  if (raw) raw.split(/\r\n|[\r\n,]/).forEach((x, i) => {
    const who = x.trim(), slug = clean(who), at = `Name ${i + 1}`, first = seen.get(slug);
    if (!who) return bad.push(`${at} is empty, so it was skipped.`);
    if (!slug) return bad.push(`${at}, "${who}", has no letters or numbers, so it has no link.`);
    if (first) return bad.push(first.who.toLowerCase() === who.toLowerCase() ? `${at}, "${who}", is a duplicate of name ${first.n}, so it was left out.` : `${at}, "${who}", and name ${first.n}, "${first.who}", both become ${slug}. Change one of them to get a link for each.`);
    seen.set(slug, { who, n: i + 1 });
    const value = camp ? `${camp}-${slug}` : slug;
    if (new TextEncoder().encode(value).length > 200) return bad.push(`${at} makes a campaign value over 200 bytes. Shorten the name or the campaign.`);
    if (!base) return;
    const u = new URL(base.href);
    for (const k of KEYS) u.searchParams.delete(k);
    u.searchParams.set("utm_source", plat.dataset.value); u.searchParams.set("utm_medium", "influencer"); u.searchParams.set("utm_campaign", value);
    links.push({ who, value, href: u.href });
  });
  const flagged = bad.length - notes;
  f.url.setAttribute("aria-invalid", String(!base));
  f.names.setAttribute("aria-invalid", String(!raw || flagged > 0));
  msg.textContent = !base ? "Enter a full landing page URL, starting with https://" : !raw ? "Paste at least one creator name." : `${links.length} ${links.length === 1 ? "link" : "links"} made` + (flagged ? `, ${flagged} ${flagged === 1 ? "name" : "names"} flagged below.` : ".");
  issues.replaceChildren(...bad.map((t) => { const li = document.createElement("li"); li.textContent = t; return li; }));
  issues.style.display = bad.length ? "" : "none";
  chan.textContent = `Virling channel for these links: ${channel}, when a click has no referrer or comes from ${name}. A referrer from another site decides the channel instead.`;
  all.disabled = csv.disabled = !links.length;
  out.replaceChildren(...links.map(({ who, href }, i) => {
    const row = document.createElement("div"), k = document.createElement("span"), o = document.createElement("output"), b = document.createElement("button");
    row.className = "tool-out"; k.className = "dim"; k.id = `inf-who-${i}`; k.style.overflowWrap = "anywhere"; k.textContent = `${who}: ${channel}`; o.textContent = href;
    b.className = "btn sm"; b.type = "button"; b.textContent = "Copy link"; b.setAttribute("aria-describedby", k.id); b.addEventListener("click", () => copy(b, href, "Copy link"));
    row.append(k, o, b);
    return row;
  }));
};
for (const box of document.querySelectorAll("[data-select]")) {
  const btn = box.querySelector("button"), menu = box.querySelector("ul"), items = [...menu.children];
  const mark = (el) => { items.forEach((i) => i.classList.toggle("on", i === el)); menu.setAttribute("aria-activedescendant", el.id = btn.id + "-" + el.dataset.value); };
  const show = (open) => {
    menu.hidden = !open;
    btn.setAttribute("aria-expanded", String(open));
    if (open) { mark(items.find((i) => i.getAttribute("aria-selected") === "true")); menu.focus(); }
  };
  const pick = (el) => {
    items.forEach((i) => i.setAttribute("aria-selected", String(i === el)));
    btn.dataset.value = el.dataset.value;
    btn.querySelector("span").textContent = el.textContent;
    show(false);
    btn.focus();
    build();
  };
  btn.addEventListener("click", () => show(menu.hidden));
  btn.addEventListener("keydown", (e) => { if (e.key === "ArrowDown" || e.key === "ArrowUp") { e.preventDefault(); show(true); } });
  items.forEach((i) => { i.addEventListener("click", () => pick(i)); i.addEventListener("mousemove", () => mark(i)); });
  menu.addEventListener("keydown", (e) => {
    const at = items.findIndex((i) => i.classList.contains("on"));
    if (e.key === "ArrowDown" || e.key === "ArrowUp") { e.preventDefault(); mark(items[(at + (e.key === "ArrowDown" ? 1 : items.length - 1)) % items.length]); }
    else if (e.key === "Enter" || e.key === " ") { e.preventDefault(); pick(items[at]); }
    else if (e.key === "Escape" || e.key === "Tab") { show(false); btn.focus(); }
  });
  document.addEventListener("click", (e) => { if (!menu.hidden && !box.contains(e.target)) show(false); });
}
f.addEventListener("input", build);
f.addEventListener("submit", (e) => e.preventDefault());
all.addEventListener("click", () => copy(all, links.map((l) => `${l.who}: ${l.href}`).join("\n") + "\n", "Copy all links"));
csv.addEventListener("click", () => {
  const channel = document.querySelector("#plat-menu [aria-selected=true]").dataset.channel;
  const rows = [["creator", "link", "utm_source", "utm_medium", "utm_campaign", "virling_channel"]].concat(links.map((l) => [l.who.replace(/^[=+\-@\s]+/, ""), l.href, plat.dataset.value, "influencer", l.value, channel]));
  const a = document.createElement("a"), href = URL.createObjectURL(new Blob(["\ufeff" + rows.map((r) => r.map(cell).join(",")).join("\r\n")], { type: "text/csv;charset=utf-8" }));
  a.href = href; a.download = "influencer-utm-links.csv"; a.click();
  setTimeout(() => URL.revokeObjectURL(href), 1000);
});
build();
