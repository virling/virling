// Error correction M: check bytes per block and number of blocks for versions 1 to 20.
const ECC = [0, 10, 16, 26, 18, 24, 16, 18, 22, 22, 26, 30, 22, 22, 24, 24, 28, 28, 26, 26, 26];
const BLOCKS = [0, 1, 1, 1, 2, 2, 4, 4, 4, 5, 5, 5, 8, 9, 9, 10, 10, 11, 13, 14, 16];
const EXP = [], LOG = [];
for (let i = 0, x = 1; i < 255; i++) { EXP[i] = x; LOG[x] = i; x = x << 1 ^ (x > 127 ? 0x11d : 0); }
const mul = (a, b) => a && b ? EXP[(LOG[a] + LOG[b]) % 255] : 0;
const rawBytes = (v) => {
  let n = (16 * v + 128) * v + 64, a = (v / 7 | 0) + 2;
  if (v > 1) n -= (25 * a - 10) * a - 55;
  if (v > 6) n -= 36;
  return n >> 3;
};
const capacity = (v) => rawBytes(v) - ECC[v] * BLOCKS[v] - (v < 10 ? 2 : 3);
const checkBytes = (data, n) => {
  let gen = [1];
  for (let i = 0; i < n; i++) gen = [...gen, 0].map((c, j) => c ^ (j ? mul(gen[j - 1], EXP[i]) : 0));
  const rem = [...data, ...Array(n).fill(0)];
  for (let i = 0; i < data.length; i++) { const k = rem[i]; gen.forEach((g, j) => { rem[i + j] ^= mul(g, k); }); }
  return rem.slice(data.length);
};
const codewords = (bytes, v) => {
  const n = bytes.length, total = rawBytes(v), count = BLOCKS[v], size = total - ECC[v] * count;
  // Byte mode 0100, the length, the bytes and a 0000 terminator, as nibbles.
  const nib = [4, ...(v < 10 ? [] : [n >> 12, n >> 8 & 15]), n >> 4 & 15, n & 15];
  for (const b of bytes) nib.push(b >> 4, b & 15);
  nib.push(0);
  const data = [];
  for (let i = 0; i < nib.length; i += 2) data.push(nib[i] << 4 | nib[i + 1]);
  for (let p = 0xec; data.length < size; p ^= 0xfd) data.push(p);
  const short = (total / count | 0) - ECC[v], longFrom = count - total % count, blocks = [], checks = [];
  for (let i = 0, at = 0; i < count; i++) {
    const len = short + (i >= longFrom ? 1 : 0);
    blocks.push(data.slice(at, at + len)); checks.push(checkBytes(blocks[i], ECC[v])); at += len;
  }
  const all = [];
  for (let i = 0; i <= short; i++) for (const b of blocks) if (i < b.length) all.push(b[i]);
  for (let i = 0; i < ECC[v]; i++) for (const c of checks) all.push(c[i]);
  return all;
};
const MASKS = [(x, y) => (x + y) % 2, (x, y) => y % 2, (x) => x % 3, (x, y) => (x + y) % 3, (x, y) => ((x / 3 | 0) + (y / 2 | 0)) % 2, (x, y) => x * y % 2 + x * y % 3, (x, y) => (x * y % 2 + x * y % 3) % 2, (x, y) => ((x + y) % 2 + x * y % 3) % 2];
const penalty = (m) => {
  const n = m.length;
  let score = 0, dark = 0;
  for (const rows of [m, m.map((_, x) => m.map((r) => r[x]))]) for (const r of rows) {
    const s = r.join("");
    for (const run of s.match(/0{5,}|1{5,}/g) || []) score += run.length - 2;
    for (let i = 0; i + 11 <= n; i++) if (/^(10111010000|00001011101)/.test(s.slice(i, i + 11))) score += 40;
  }
  for (let y = 0; y < n; y++) for (let x = 0; x < n; x++) {
    dark += m[y][x];
    if (y && x && m[y][x] === m[y - 1][x] && m[y][x] === m[y][x - 1] && m[y][x] === m[y - 1][x - 1]) score += 3;
  }
  return score + 10 * Math.floor(Math.abs(dark * 20 - n * n * 10) / (n * n));
};
// Returns rows of 0 and 1, or null when the text does not fit.
const encode = (text) => {
  const bytes = [...new TextEncoder().encode(text)];
  let v = 1;
  while (v < ECC.length && capacity(v) < bytes.length) v++;
  if (v === ECC.length) return null;
  const n = 17 + 4 * v, m = Array.from({ length: n }, () => Array(n).fill(0)), fixed = m.map((r) => r.slice());
  const set = (x, y, d) => { m[y][x] = d ? 1 : 0; fixed[y][x] = 1; };
  for (let i = 0; i < n; i++) { set(6, i, i % 2 === 0); set(i, 6, i % 2 === 0); }
  for (const [cx, cy] of [[3, 3], [n - 4, 3], [3, n - 4]]) for (let dy = -4; dy < 5; dy++) for (let dx = -4; dx < 5; dx++) {
    const x = cx + dx, y = cy + dy, d = Math.max(Math.abs(dx), Math.abs(dy));
    if (x >= 0 && y >= 0 && x < n && y < n) set(x, y, d !== 2 && d !== 4);
  }
  if (v > 1) {
    const count = (v / 7 | 0) + 2, step = Math.ceil((n - 13) / (2 * count - 2)) * 2, at = [6];
    for (let i = count - 1; i > 0; i--) at.push(n - 7 - (i - 1) * step);
    at.forEach((cx, i) => at.forEach((cy, j) => {
      if ((!i && !j) || (!i && j === count - 1) || (!j && i === count - 1)) return;
      for (let dy = -2; dy < 3; dy++) for (let dx = -2; dx < 3; dx++) set(cx + dx, cy + dy, Math.max(Math.abs(dx), Math.abs(dy)) !== 1);
    }));
  }
  if (v > 6) {
    let rem = v;
    for (let i = 0; i < 12; i++) rem = rem << 1 ^ (rem >> 11) * 0x1f25;
    for (let i = 0, bits = v << 12 | rem; i < 18; i++) { const a = n - 11 + i % 3, b = i / 3 | 0; set(a, b, bits >> i & 1); set(b, a, bits >> i & 1); }
  }
  const format = (mask) => {
    let rem = mask;
    for (let i = 0; i < 10; i++) rem = rem << 1 ^ (rem >> 9) * 0x537;
    const bits = (mask << 10 | rem) ^ 0x5412;
    for (let i = 0; i < 15; i++) {
      const d = bits >> i & 1;
      if (i < 8) { set(8, i + (i > 5 ? 1 : 0), d); set(n - 1 - i, 8, d); }
      else { set(i === 8 ? 7 : 14 - i, 8, d); set(8, n - 15 + i, d); }
    }
    set(8, n - 8, 1);
  };
  format(0);
  const words = codewords(bytes, v);
  for (let right = n - 1, i = 0; right > 0; right -= right === 8 ? 3 : 2) for (let k = 0; k < n; k++) for (let x = right; x > right - 2; x--) {
    const y = right + 1 & 2 ? k : n - 1 - k;
    if (!fixed[y][x] && i < words.length * 8) { m[y][x] = words[i >> 3] >> 7 - (i & 7) & 1; i++; }
  }
  const base = m.map((r) => r.slice());
  let best, low = Infinity;
  MASKS.forEach((f, mask) => {
    for (let y = 0; y < n; y++) for (let x = 0; x < n; x++) if (!fixed[y][x]) m[y][x] = base[y][x] ^ (f(x, y) === 0 ? 1 : 0);
    format(mask);
    const p = penalty(m);
    if (p < low) { low = p; best = m.map((r) => r.slice()); }
  });
  return best;
};
const svg = (m) => {
  const n = m.length + 8;
  let d = "";
  m.forEach((r, y) => r.forEach((c, x) => { if (c) d += `M${x + 4} ${y + 4}h1v1h-1z`; }));
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${n} ${n}" width="1024" height="1024" style="display:block;width:100%;max-width:260px;height:auto" shape-rendering="crispEdges"><rect width="${n}" height="${n}" fill="#fff"/><path d="${d}" fill="#000"/></svg>`;
};

const form = document.getElementById("qr"), msg = document.getElementById("qr-msg"), box = document.getElementById("qr-code"), link = document.getElementById("qr-out");
const svgBtn = document.getElementById("qr-svg"), pngBtn = document.getElementById("qr-png"), copyBtn = document.getElementById("qr-copy");
let code = null;
const show = (text, href, m) => {
  code = m;
  msg.textContent = text; link.textContent = href;
  box.hidden = svgBtn.disabled = pngBtn.disabled = !m;
  copyBtn.disabled = !href;
  box.innerHTML = m ? svg(m) : "";
  if (m) { box.setAttribute("role", "img"); box.setAttribute("aria-label", "QR code for " + href); }
};
const build = () => {
  let u;
  const raw = form.url.value.trim();
  if (!raw) return show("Fill in the page URL and a source.", "", null);
  try { u = new URL(raw); } catch { u = null; }
  if (!u || !/^https?:\/\/[^/]/i.test(raw) || !/^https?:$/.test(u.protocol)) return show("Enter the full page URL, starting with https://", "", null);
  for (const k of ["utm_source", "utm_medium", "utm_campaign"]) {
    const v = form[k].value.trim().replace(/\s+/g, "-").toLowerCase();
    if (v) u.searchParams.set(k, v); else u.searchParams.delete(k);
  }
  if (!u.searchParams.has("utm_source")) return show("Add at least a source.", "", null);
  const m = encode(u.href);
  if (!m) return show(`This link is ${u.href.length} characters long and a code here holds at most ${capacity(ECC.length - 1)}. Shorten the page URL or the campaign, or use a short link.`, u.href, null);
  show(`Your code: version ${(m.length - 17) / 4}, ${m.length} by ${m.length} modules`, u.href, m);
};
const save = (blob, ext) => {
  const a = document.createElement("a"), name = form.utm_campaign.value.trim().toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "");
  a.href = URL.createObjectURL(blob); a.download = (name || "qr-code") + ext; a.click();
  setTimeout(() => URL.revokeObjectURL(a.href), 1000);
};
form.addEventListener("input", build);
form.addEventListener("submit", (e) => e.preventDefault());
svgBtn.addEventListener("click", () => save(new Blob([svg(code).replace(/ style="[^"]*"/, "")], { type: "image/svg+xml" }), ".svg"));
pngBtn.addEventListener("click", () => {
  const n = code.length + 8, s = Math.ceil(1024 / n), c = document.createElement("canvas"), g = c.getContext("2d");
  c.width = c.height = n * s;
  g.fillStyle = "#fff"; g.fillRect(0, 0, n * s, n * s);
  g.fillStyle = "#000";
  code.forEach((r, y) => r.forEach((d, x) => { if (d) g.fillRect((x + 4) * s, (y + 4) * s, s, s); }));
  c.toBlob((b) => save(b, ".png"), "image/png");
});
copyBtn.addEventListener("click", async () => {
  try { await navigator.clipboard.writeText(link.textContent); copyBtn.textContent = "Copied"; } catch { copyBtn.textContent = "Copy failed"; }
  setTimeout(() => (copyBtn.textContent = "Copy link"), 1500);
});
build();
