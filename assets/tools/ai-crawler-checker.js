const BOTS = [["GPTBot", "OpenAI", "trains models"], ["OAI-SearchBot", "OpenAI", "ChatGPT search"], ["ChatGPT-User", "OpenAI", "fetches a page a user asked about"], ["ClaudeBot", "Anthropic", "trains models"], ["Claude-SearchBot", "Anthropic", "Claude search"], ["Claude-User", "Anthropic", "fetches a page a user asked about"], ["PerplexityBot", "Perplexity", "Perplexity search"], ["Perplexity-User", "Perplexity", "fetches a page a user asked about"], ["Google-Extended", "Google", "Gemini training and grounding"], ["Applebot-Extended", "Apple", "Apple Intelligence training"], ["Amazonbot", "Amazon", "Amazon products, may train models"], ["meta-externalagent", "Meta", "trains Meta AI"], ["Bytespider", "ByteDance", "trains models"], ["CCBot", "Common Crawl", "open dataset many models train on"]];
const f = document.getElementById("robots"), out = document.getElementById("robots-out");
const groups = (txt) => {
  const gs = []; let cur = null, inAgents = false;
  for (let line of txt.split(/\r?\n/)) {
    line = line.replace(/#.*/, "").trim();
    const m = line.match(/^([A-Za-z-]+)\s*:\s*(.*)$/); if (!m) continue;
    const key = m[1].toLowerCase(), val = m[2].trim();
    if (key === "user-agent") { if (!inAgents) { cur = { agents: [], rules: [] }; gs.push(cur); } cur.agents.push(val.toLowerCase()); inAgents = true; }
    else if ((key === "allow" || key === "disallow") && cur) { inAgents = false; cur.rules.push({ allow: key === "allow", path: val }); }
    else inAgents = false;
  }
  return gs;
};
const re = (p) => new RegExp("^" + p.replace(/[.+?^{}()|[\]\\]/g, "\\$&").replace(/\*/g, ".*").replace(/\\\$$/, "$"));
const verdict = (gs, bot, path) => {
  const b = bot.toLowerCase();
  let g = gs.filter((x) => x.agents.some((a) => a !== "*" && b.includes(a)));
  let who = bot;
  if (!g.length) { g = gs.filter((x) => x.agents.includes("*")); who = "*"; }
  if (!g.length) return ["Allowed", "no rule names it"];
  let best = null;
  for (const r of g.flatMap((x) => x.rules)) {
    if (r.path === "") continue;
    if (re(r.path).test(path) && (!best || r.path.length > best.path.length || (r.path.length === best.path.length && r.allow))) best = r;
  }
  if (!best) return ["Allowed", who === "*" ? "the * group allows it" : "its group has no matching rule"];
  return [best.allow ? "Allowed" : "Blocked", `${best.allow ? "Allow" : "Disallow"}: ${best.path}` + (who === "*" ? " in the * group" : "")];
};
const check = () => {
  const gs = groups(f.txt.value), path = f.path.value.trim() || "/";
  if (!f.txt.value.trim()) { out.innerHTML = '<p class="dim">Paste a robots.txt to see which AI crawlers it lets in. An empty file allows every crawler.</p>'; return; }
  out.innerHTML = '<div class="tr th"><span>Crawler</span><span>What it does</span><span>' + path.replace(/</g, "&lt;") + '</span></div>' + BOTS.map(([bot, co, what]) => {
    const [v, why] = verdict(gs, bot, path);
    return `<div class="tr"><span><b>${bot}</b><small>${co}</small></span><span class="dim">${what}</span><span class="${v === "Blocked" ? "no" : "yes"}" title="${why}">${v}<small>${why}</small></span></div>`;
  }).join("");
};
f.addEventListener("input", check);
check();
