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
