for (const button of document.querySelectorAll("[data-copy-snippet]")) {
  const snippet = button.parentElement.querySelector("[data-snippet]");
  button.addEventListener("click", async () => {
    await navigator.clipboard.writeText(snippet.textContent);
    window.virling && virling("goal", "copy_snippet");
    button.textContent = "Copied";
    setTimeout(() => { button.textContent = "Copy"; }, 2000);
  });
}

for (const mini of document.querySelectorAll("[data-mini]")) {
  const button = mini.querySelector("button");
  button.addEventListener("click", () => {
    const open = mini.classList.toggle("open");
    button.setAttribute("aria-expanded", String(open));
    button.querySelector("span").textContent = open ? button.dataset.hide : button.dataset.show;
  });
}

// Diagrams load just before they scroll into view, keeping the first HTML small.
const loadDiagrams = (box) => {
  for (const el of box.querySelectorAll("[data-dg]:not([data-loaded])")) {
    el.dataset.loaded = "1";
    fetch(el.dataset.dg).then((r) => r.text()).then((svg) => { el.innerHTML = svg; el.style.aspectRatio = ""; }).catch(() => {});
  }
};
const dgBoxes = new Set([...document.querySelectorAll("[data-dg]")].map((el) => el.parentElement));
if ("IntersectionObserver" in window) {
  const seen = new IntersectionObserver((entries) => {
    for (const e of entries) if (e.isIntersecting) { seen.unobserve(e.target); loadDiagrams(e.target); }
  }, { rootMargin: "800px 0px" });
  dgBoxes.forEach((box) => seen.observe(box));
} else {
  dgBoxes.forEach(loadDiagrams);
}

document.addEventListener("click", (e) => {
  const el = e.target.closest && e.target.closest("[data-goal]");
  if (el && window.virling) virling("goal", el.dataset.goal);
}, true);

const modelContext = document.modelContext || navigator.modelContext;
if (modelContext && modelContext.registerTool) {
  const stop = new AbortController();
  addEventListener("pagehide", () => stop.abort());
  const say = (t) => ({ content: [{ type: "text", text: t }] });
  const pages = { home: "/", pricing: "/pricing", "self-host": "/self-host", agency: "/agency", demo: "/demo", integrations: "/integrations", changelog: "/changelog", blog: "/blog" };
  modelContext.registerTool({
    name: "open_page",
    description: "Open a page of the Virling site.",
    inputSchema: { type: "object", properties: { page: { type: "string", enum: Object.keys(pages) } }, required: ["page"] },
    execute: async ({ page }) => {
      if (!pages[page]) return say("Unknown page.");
      location.href = pages[page];
      return say("Opening " + page + ".");
    },
  }, { signal: stop.signal });
  modelContext.registerTool({
    name: "read_page",
    description: "Read the page that is open now as Markdown.",
    inputSchema: { type: "object", properties: {} },
    execute: async () => {
      const path = location.pathname.replace(/\/$/, "") || "/index";
      const res = await fetch(path + ".md");
      return say(res.ok ? await res.text() : "No Markdown copy of this page.");
    },
  }, { signal: stop.signal });
  modelContext.registerTool({
    name: "start_trial",
    description: "Open the sign-in page of hosted Virling to start a 14-day free trial. A person signs in there with their email.",
    inputSchema: { type: "object", properties: {} },
    execute: async () => {
      location.href = "https://app.virling.com/login";
      return say("Opening the sign-in page.");
    },
  }, { signal: stop.signal });
}

// Links into the app carry the visitor ID, so a new account and its plan are credited to the visit that brought it.
const toApp = (a) => {
  const vid = document.cookie.match(/(?:^|; )virling_vid=([^;]+)/)?.[1];
  if (!vid || !/^[A-Za-z0-9-]{8,64}$/.test(vid)) return;
  const url = new URL(a.href);
  url.searchParams.set("vid", vid);
  a.href = url.href;
};
document.querySelectorAll('a[href^="https://app.virling.com"]').forEach(toApp);
document.addEventListener("click", (e) => {
  const a = e.target.closest?.('a[href^="https://app.virling.com"]');
  if (a) toApp(a);
}, true);

const navMenu = document.querySelector(".nav-m");
if (navMenu) {
  document.addEventListener("keydown", (e) => {
    if (e.key === "Escape" && navMenu.open) { navMenu.open = false; navMenu.querySelector("summary").focus(); }
  });
  document.addEventListener("click", (e) => { if (navMenu.open && !navMenu.contains(e.target)) navMenu.open = false; });
  navMenu.addEventListener("focusout", (e) => { if (e.relatedTarget && !navMenu.contains(e.relatedTarget)) navMenu.open = false; });
}

// Dark is the default; a saved Auto, Light or Dark is applied by the head script before first paint.
const root = document.documentElement;
const themeButtons = document.querySelectorAll(".theme button");
const themeColors = document.querySelectorAll('meta[name="theme-color"]');
const setTheme = (t) => {
  root.dataset.theme = t;
  themeButtons.forEach((b) => b.setAttribute("aria-pressed", String(b.dataset.set === t)));
  themeColors.forEach((m) => {
    m.dataset.system ||= m.content;
    m.content = t === "dark" ? "#14110F" : t === "light" ? "#F5F0E9" : m.dataset.system;
  });
};
setTheme(root.dataset.theme);
themeButtons.forEach((b) => b.addEventListener("click", () => {
  setTheme(b.dataset.set);
  try { localStorage.setItem("theme", b.dataset.set); } catch {}
}));

// Tables and code that scroll sideways take focus, so the keyboard can scroll them.
document.querySelectorAll('main pre, main div[style*="overflow-x"], main .sc-scroll, main .dia').forEach((el) => {
  if (el.scrollWidth > el.clientWidth) el.tabIndex = 0;
});

// FAQ answers are open without JS; with JS all but the first collapse.
document.querySelectorAll(".qa button[aria-expanded]").forEach((b, i) => {
  const answer = document.getElementById(b.getAttribute("aria-controls"));
  const set = (open) => { b.setAttribute("aria-expanded", String(open)); answer.hidden = !open; };
  set(i === 0);
  b.addEventListener("click", () => set(b.getAttribute("aria-expanded") !== "true"));
});

// The head script adds .play and .story only when motion is allowed.
const heroFrame = document.getElementById("hero-frame");
const replay = document.querySelector(".replay");
if (root.classList.contains("play")) {
  const story = new IntersectionObserver((entries) => {
    for (const e of entries) if (e.isIntersecting) { e.target.classList.add("in"); story.unobserve(e.target); }
  }, { threshold: 1, rootMargin: "0px 0px -10% 0px" });
  document.querySelectorAll(".blk .is-credited").forEach((r) => story.observe(r));
}
if (root.classList.contains("play") && heroFrame && replay) {
  const icons = {
    Pause: '<path d="M8 5v14M16 5v14"/>',
    Play: '<path d="M7 5l12 7-12 7z"/>',
    Replay: '<path d="M3 12a9 9 0 1 0 3-6.7L3 8"/><path d="M3 3v5h5"/>',
  };
  const show = (s) => {
    replay.dataset.state = s;
    replay.innerHTML = '<svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">' + icons[s] + "</svg>" + s + '<span class="sr"> the example animation</span>';
  };
  show("Pause");
  replay.hidden = false;
  new IntersectionObserver((entries) => heroFrame.classList.toggle("paused", !entries[0].isIntersecting), { threshold: 0.25 }).observe(heroFrame);
  heroFrame.addEventListener("animationend", (e) => {
    if (e.animationName === "hUp") { heroFrame.classList.remove("held"); show("Replay"); }
  });
  replay.addEventListener("click", () => {
    const s = replay.dataset.state;
    if (s === "Pause") { heroFrame.classList.add("held"); show("Play"); return; }
    if (s === "Play") { heroFrame.classList.remove("held"); show("Pause"); return; }
    root.classList.remove("play");
    void heroFrame.offsetWidth;
    heroFrame.style.setProperty("--delay", ".3s");
    root.classList.add("play");
    show("Pause");
  });
}
