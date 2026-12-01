// Runs the package against the real assets/v.js in a fake browser: node --test npm/virling-tracker/test/tracker.test.js
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { register } from "node:module";
import vm from "node:vm";

const V = readFileSync(new URL("../../../assets/v.js", import.meta.url), "utf8");
const REACT = "data:text/javascript," + encodeURIComponent("export const useEffect = (f) => f();");
register("data:text/javascript," + encodeURIComponent(`export const resolve = (s, c, next) => s == "react" ? { url: ${JSON.stringify(REACT)}, shortCircuit: true } : next(s, c);`));

let fresh = 0;
const load = () => import(`../index.js?${fresh++}`);
const tick = () => new Promise((r) => setTimeout(r));

// A page whose <head> runs v.js when the package appends it, or fails to load it when blocked.
function page(url = "https://example.com/pricing", { blocked = false } = {}) {
  const loc = new URL(url);
  const beacons = [];
  const posts = [];
  const tags = [];
  let cookie = "";
  const win = { addEventListener() {} };
  const document = {
    currentScript: null,
    referrer: "",
    hidden: false,
    get cookie() { return cookie; },
    set cookie(v) { if (!/max-age=0/.test(v)) cookie = v.split(";")[0]; },
    createElement: (kind) => {
      const attrs = {};
      return kind == "canvas" ? { getContext: () => null } : {
        attrs,
        setAttribute: (k, v) => (attrs[k] = v),
        getAttribute: (k) => attrs[k] ?? null,
        hasAttribute: (k) => k in attrs,
      };
    },
    head: {
      appendChild(tag) {
        tags.push(tag);
        if (!blocked) {
          document.currentScript = tag;
          vm.runInContext(V, ctx);
          document.currentScript = null;
        }
        setTimeout(() => (blocked ? tag.onerror : tag.onload)());
      },
    },
    querySelectorAll: () => [],
    addEventListener() {},
  };
  const navigator = { language: "en", languages: ["en"], sendBeacon: (u, b) => beacons.push([String(u), JSON.parse(b)[0]]) };
  const ctx = vm.createContext({ window: win, document, navigator, location: loc, URL, screen: { width: 1440 }, devicePixelRatio: 2,
    performance: { getEntriesByType: () => [] }, history: { pushState() {}, replaceState() {} }, setInterval() {} });
  Object.assign(globalThis, { window: win, document, location: loc });
  globalThis.fetch = async (u, o) => posts.push([u, JSON.parse(o.body)]);
  return { win, tags, beacons, posts };
}

test("init adds the script once and the queued goal reaches it", async () => {
  const p = page();
  const v = await load();
  v.track("signup");
  v.init({ site: "example.com", src: "https://stats.example.com/v.js", cookieless: true, dev: false });
  v.init({ site: "other.com" });
  assert.equal(p.tags.length, 1);
  assert.equal(p.tags[0].src, "https://stats.example.com/v.js");
  assert.deepEqual(p.tags[0].attrs, { "data-site": "example.com", "data-cookieless": "" });
  v.track("demo request");
  const goals = p.beacons.filter(([, e]) => e.n == "goal");
  assert.deepEqual(goals.map(([, e]) => e.g), ["signup", "demo request"]);
  assert.equal(goals[0][0], "https://stats.example.com/api/event");
  assert.ok(p.beacons.some(([, e]) => e.n == "pageview"));
});

test("identify sends the email with the visitor ID", async () => {
  const p = page();
  const v = await load();
  v.init({ site: "example.com", src: "https://stats.example.com/v.js" });
  await v.identify("ann@example.com");
  const vid = v.visitorId();
  assert.match(vid, /^v[a-z0-9]+$/);
  assert.deepEqual(p.posts, [["https://stats.example.com/api/event", { n: "identify", u: "https://example.com/pricing", s: "example.com", v: vid, m: "ann@example.com" }]]);
});

test("identify uses the api option", async () => {
  const p = page();
  const v = await load();
  v.init({ site: "example.com", api: "https://example.com/stats/event" });
  assert.equal(p.tags[0].attrs["data-api"], "https://example.com/stats/event");
  await v.identify("ann@example.com");
  assert.equal(p.posts[0][0], "https://example.com/stats/event");
});

test("nothing is identified when the script does not track or is blocked", async () => {
  for (const [url, opts] of [["http://localhost:3000/", {}], ["https://example.com/", { blocked: true }]]) {
    const p = page(url, opts);
    const v = await load();
    v.init({ site: "example.com" });
    v.track("signup");
    await v.identify("ann@example.com");
    assert.deepEqual(p.posts, []);
    assert.deepEqual(p.beacons, []);
    assert.equal(v.visitorId(), null);
  }
});

test("every function is a no-op during server rendering", async () => {
  for (const k of ["window", "document", "location"]) delete globalThis[k];
  const v = await load();
  v.init({ site: "example.com" });
  v.track("signup");
  v.consent();
  await v.identify("ann@example.com");
  assert.equal(v.visitorId(), null);
});

test("the React component adds the script and renders nothing", async () => {
  const p = page();
  const { Virling, track } = await import("../react.js");
  assert.equal(Virling({ site: "example.com", src: "https://stats.example.com/v.js" }), null);
  track("signup");
  await tick();
  assert.equal(p.tags.length, 1);
  assert.deepEqual(p.beacons.map(([, e]) => e.g || e.n), ["pageview", "signup"]);
});
