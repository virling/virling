const f = document.getElementById("soc"), out = document.getElementById("soc-out"), msg = document.getElementById("soc-msg"), all = document.getElementById("soc-all");
const P = [
  ["X", "x", "social", ""],
  ["LinkedIn", "linkedin", "social", ""],
  ["Instagram bio", "instagram", "social", "bio"],
  ["TikTok bio", "tiktok", "social", "bio"],
  ["YouTube description", "youtube", "social", "description"],
  ["Reddit", "reddit", "social", ""],
  ["Threads", "threads", "social", ""],
  ["Bluesky", "bluesky", "social", ""],
  ["Discord", "discord", "social", ""],
  ["Newsletter", "newsletter", "email", ""],
];
let links = [];
const copy = async (b, text, label) => { try { await navigator.clipboard.writeText(text); b.textContent = "Copied"; } catch { b.textContent = "Copy blocked"; } setTimeout(() => (b.textContent = label), 1500); };
const build = () => {
  let base;
  try { base = new URL(f.url.value.trim()); } catch { base = null; }
  const c = f.campaign.value.trim().toLowerCase().replace(/\s+/g, "-");
  links = base ? P.map(([name, s, m, ct]) => {
    const u = new URL(base.href);
    for (const k of ["utm_source", "utm_medium", "utm_campaign", "utm_term", "utm_content"]) u.searchParams.delete(k);
    u.searchParams.set("utm_source", s); u.searchParams.set("utm_medium", m);
    if (c) u.searchParams.set("utm_campaign", c);
    if (ct) u.searchParams.set("utm_content", ct);
    return [name, u.href];
  }) : [];
  msg.textContent = base ? (c ? "One link per platform" : "Add a campaign name to group these links") : "Fill in a full landing page URL, starting with https://";
  all.disabled = !base;
  out.replaceChildren(...links.map(([name, href]) => {
    const row = document.createElement("div"), k = document.createElement("span"), o = document.createElement("output"), b = document.createElement("button");
    row.className = "tool-out"; k.className = "dim"; k.textContent = name; o.textContent = href;
    b.className = "btn sm"; b.type = "button"; b.textContent = "Copy link"; b.addEventListener("click", () => copy(b, href, "Copy link"));
    row.append(k, o, b);
    return row;
  }));
};
f.addEventListener("input", build);
f.addEventListener("submit", (e) => e.preventDefault());
all.addEventListener("click", () => copy(all, links.map(([n, h]) => `${n}: ${h}`).join("\n") + "\n", "Copy all links"));
build();
