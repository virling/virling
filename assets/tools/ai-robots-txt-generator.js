const bots = document.getElementById("bots"), f = document.getElementById("opts"), out = document.getElementById("rt-out"), msg = document.getElementById("rt-msg"), copy = document.getElementById("rt-copy"), dl = document.getElementById("rt-dl");
const WHOLE = /^\/(\*+\$?)?$/;
const problem = (p) => !p.startsWith("/") ? "must start with /, such as /members/" : WHOLE.test(p) ? "covers the whole site, so choose Block for the crawler instead" : /\s/.test(p) ? "has a space, so write it as %20" : p.includes("#") ? "has a #, which starts a comment in robots.txt" : /[^\x21-\x7e]/.test(p) ? "has special characters, so copy the encoded path from your browser's address bar" : "";
const sitemap = (v) => { if (!/^https?:\/\/[^\s#]+$/i.test(v)) return ""; try { return new URL(v).href; } catch { return ""; } };
const flag = (el, bad) => { if (bad) el.setAttribute("aria-invalid", "true"); else el.removeAttribute("aria-invalid"); };
const render = () => {
  const on = [...bots.querySelectorAll("input:checked")], names = (v) => on.filter((i) => i.value === v).map((i) => `User-agent: ${i.name}`);
  const block = names("block"), allow = names("allow"), paths = [], notes = [];
  f.paths.value.split(/\r?\n/).forEach((line, i) => {
    const p = line.trim(), why = p && problem(p);
    if (why) notes.push(`Path line ${i + 1} was left out: it ${why}.`);
    else if (p && !paths.includes(p)) paths.push(p);
  });
  flag(f.paths, notes.length);
  if (paths.length && !allow.length) notes.push("Every crawler is blocked, so the disallowed paths are not used.");
  const typed = f.sitemap.value.trim(), map = sitemap(typed);
  flag(f.sitemap, typed && !map);
  if (typed && !map) notes.push("The sitemap was left out: it needs a full address, such as https://example.com/sitemap.xml.");
  const parts = [];
  if (block.length) parts.push(["# AI crawlers asked to stay out", ...block, "Disallow: /"]);
  if (allow.length) parts.push(["# AI crawlers allowed", ...allow, "Allow: /", ...paths.map((p) => `Disallow: ${p}`)]);
  if (map) parts.push([`Sitemap: ${map}`]);
  out.textContent = parts.map((p) => p.join("\n")).join("\n\n") + "\n";
  msg.textContent = notes.join(" ");
  dl.href = "data:text/plain;charset=utf-8," + encodeURIComponent(out.textContent);
};
bots.addEventListener("change", render);
bots.addEventListener("click", (e) => {
  const b = e.target.closest("[data-all]");
  if (!b) return;
  b.closest("[role=group]").querySelectorAll(`input[value="${b.dataset.all}"]`).forEach((i) => (i.checked = true));
  render();
});
f.addEventListener("input", render);
f.addEventListener("submit", (e) => e.preventDefault());
copy.addEventListener("click", async () => { await navigator.clipboard.writeText(out.textContent); copy.textContent = "Copied"; setTimeout(() => (copy.textContent = "Copy"), 1500); });
render();
