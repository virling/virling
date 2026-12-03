// Loads the Virling script once and wraps its commands; every function is a no-op without a browser.
let options;
let ready;

const queue = () =>
  (window.virling ||= function () {
    (window.virling.q ||= []).push(arguments);
  });

export function init({ site, src = "https://app.virling.com/v.js", api, cookieless, respectGpc, dev } = {}) {
  if (typeof document == "undefined" || options) return;
  if (!site) throw new Error("virling-tracker: init() needs site");
  options = { site, endpoint: api || new URL("/api/event", new URL(src, location.href)).href };
  queue();
  const tag = document.createElement("script");
  const attrs = { "data-site": site, "data-api": api, "data-cookieless": cookieless, "data-respect-gpc": respectGpc, "data-dev": dev };
  for (const [k, v] of Object.entries(attrs)) if (v) tag.setAttribute(k, v === true ? "" : v);
  ready = new Promise((done) => (tag.onload = tag.onerror = done));
  tag.src = src;
  document.head.appendChild(tag);
}

export function track(goal) {
  if (typeof window != "undefined" && goal) queue()("goal", "" + goal);
}

export function consent() {
  if (typeof window != "undefined") queue()("consent");
}

export function visitorId() {
  return (typeof window != "undefined" && window.virling?.vid?.()) || null;
}

export async function identify(email) {
  if (!options || !email) return;
  await ready;
  // The script left the queue stub in place when it chose not to track, so identify sends nothing either.
  if (!window.virling?.vid) return;
  const body = JSON.stringify({ n: "identify", u: location.href, s: options.site, v: visitorId() || undefined, m: "" + email });
  await fetch(options.endpoint, { method: "POST", body, keepalive: true }).catch(() => {});
}
