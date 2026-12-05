const f = document.getElementById("utm"), out = document.getElementById("utm-out"), copy = document.getElementById("utm-copy");
const build = () => {
  let u;
  try { u = new URL(f.url.value.trim()); } catch { out.textContent = "Fill in the page URL and a source."; copy.disabled = true; return; }
  for (const k of ["utm_source", "utm_medium", "utm_campaign", "utm_term", "utm_content"]) {
    let v = f[k].value.trim().replace(/\s+/g, "-");
    if (f.lower.checked) v = v.toLowerCase();
    if (v) u.searchParams.set(k, v); else u.searchParams.delete(k);
  }
  const ok = u.searchParams.has("utm_source");
  out.textContent = ok ? u.href : "Add at least a source.";
  copy.disabled = !ok;
};
f.addEventListener("input", build);
copy.addEventListener("click", async () => { await navigator.clipboard.writeText(out.textContent); copy.textContent = "Copied"; setTimeout(() => (copy.textContent = "Copy link"), 1500); });
build();
