const APP = "https://app.virling.com";
const f = document.getElementById("ac"), go = document.getElementById("ac-go"), st = document.getElementById("ac-status");
let token = "", widget = null;
const say = (t) => { st.textContent = t; };
const ready = (key) => {
  window.acReady = () => {
    widget = window.turnstile.render("#ac-human", { sitekey: key, action: "ai-check", callback: (t) => { token = t; go.disabled = false; say(""); }, "expired-callback": () => { token = ""; go.disabled = true; }, "error-callback": () => say("The human check did not load. Reload the page to try again.") });
  };
  const s = document.createElement("script");
  s.src = "https://challenges.cloudflare.com/turnstile/v0/api.js?render=explicit&onload=acReady";
  s.async = true;
  document.head.appendChild(s);
  say("");
};
fetch(APP + "/api/ai-check").then((r) => r.json().then((d) => (r.ok && d.site_key ? ready(d.site_key) : say(d.error || "The checker is unavailable right now.")))).catch(() => say("The checker is unavailable right now."));
f.addEventListener("submit", async (e) => {
  e.preventDefault();
  const domain = f.elements.domain.value.trim(), questions = [...f.querySelectorAll("input[name=q]")].map((i) => i.value.trim()).filter(Boolean);
  if (!domain) return say("Enter your domain, such as example.com.");
  if (!questions.length) return say("Enter at least one question.");
  if (questions.some((q) => q.length < 10 || q.length > 150)) return say("Each question needs 10 to 150 characters.");
  if (!token) return say("Confirm you are human first.");
  go.disabled = true;
  say("Asking ChatGPT, Claude, Perplexity and Gemini. This takes up to a minute.");
  try {
    const r = await fetch(APP + "/api/ai-check", { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ domain, questions, token }) });
    const d = await r.json();
    if (r.ok && typeof d.url === "string" && d.url.startsWith(APP + "/ai-check/")) { location.href = d.url; return; }
    say(d.error || "Something went wrong. Try again in a minute.");
  } catch { say("Something went wrong. Try again in a minute."); }
  token = "";
  if (window.turnstile && widget !== null) window.turnstile.reset(widget);
});
