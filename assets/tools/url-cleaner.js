const ALWAYS = ["gclid", "gclsrc", "gbraid", "wbraid", "gad_source", "gad_campaignid", "dclid", "srsltid", "msclkid", "fbclid", "igsh", "igshid", "ttclid", "twclid", "li_fat_id", "epik", "sccid", "rdt_cid", "yclid", "mc_cid", "mc_eid", "_kx"];
const AMBIGUOUS = ["ref", "ref_src", "referrer", "source", "src", "via", "campaign", "cid", "si", "_gl"];
const f = document.getElementById("cln"), sum = document.getElementById("cln-sum"), out = document.getElementById("cln-out"), msg = document.getElementById("cln-msg"), copy = document.getElementById("cln-copy");
const esc = (s) => s.replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]);
const dec = (x) => { try { return decodeURIComponent(x.replace(/\+/g, " ")); } catch { return x; } };
const name = (p) => dec(p.split("=")[0]).trim();
const drop = (p) => { const k = name(p).toLowerCase(); return k.startsWith("utm_") || ALWAYS.includes(k) || (f.amb.checked && AMBIGUOUS.includes(k)); };
const clean = (line) => {
  const bad = (issue) => ({ line, url: line, gone: [], issue });
  if (!/^https?:\/\//i.test(line)) return bad("Not a full URL: start it with https://");
  if (/\shttps?:\/\//i.test(line)) return bad("More than one link: put each on its own line");
  try { new URL(line); } catch { return bad("Not a valid URL: check the address"); }
  const h = line.indexOf("#"), base = h < 0 ? line : line.slice(0, h), frag = h < 0 ? "" : line.slice(h), q = base.indexOf("?");
  if (q < 0) return { line, url: line, gone: [], issue: "" };
  const parts = base.slice(q + 1).split("&"), gone = parts.filter(drop);
  if (!gone.length) return { line, url: line, gone, issue: "" };
  const left = parts.filter((p) => !drop(p)).join("&");
  return { line, url: base.slice(0, q) + (left ? "?" + left : "") + frag, gone: gone.map(name), issue: "" };
};
const run = () => {
  const rows = f.links.value.split(/\r?\n/).map((l) => l.trim()).filter(Boolean).map(clean);
  const bad = rows.filter((r) => r.issue).length, n = rows.reduce((a, r) => a + r.gone.length, 0);
  f.clean.value = rows.map((r) => r.url).join("\n");
  msg.textContent = rows.length ? `${n} parameter${n === 1 ? "" : "s"} removed.${bad ? ` ${bad} line${bad === 1 ? " is not a full link and stays" : "s are not full links and stay"} as pasted.` : ""}` : "Paste at least one link.";
  copy.disabled = !rows.length;
  sum.innerHTML = [["Links", rows.length - bad], ["Parameters removed", n], ["Lines marked", bad]].map(([k, x]) => `<div><span class="dim">${k}</span><b>${x}</b></div>`).join("");
  out.innerHTML = rows.length ? `<div class="tr th"><span>Clean link</span><span>Original</span><span>Result</span></div>` + rows.map((r) => {
    const res = r.issue ? `<b class="no">Not cleaned</b><small>${esc(r.issue)}</small>` : r.gone.length ? `<b class="yes">${r.gone.length} removed</b>` + r.gone.map((k) => `<small>${esc(k)}</small>`).join("") : `<b class="yes">Already clean</b>`;
    return `<div class="tr"><span style="word-break: break-all">${esc(r.url)}</span><span style="word-break: break-all">${esc(r.line)}</span><span style="overflow-wrap: anywhere">${res}</span></div>`;
  }).join("") : "";
};
f.addEventListener("input", run);
f.addEventListener("submit", (e) => e.preventDefault());
copy.addEventListener("click", async () => { try { await navigator.clipboard.writeText(f.clean.value); copy.textContent = "Copied"; } catch { copy.textContent = "Copy blocked"; } setTimeout(() => (copy.textContent = "Copy clean links"), 1500); });
run();
