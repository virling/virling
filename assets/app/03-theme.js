
// The theme switch in the account menu saves to the account setting and applies it without a reload.
for (const form of document.querySelectorAll("[data-theme-pick]")) {
  const root = document.documentElement;
  const mark = () => {
    for (const b of form.querySelectorAll("button")) b.setAttribute("aria-pressed", b.value === (root.dataset.theme || "auto"));
  };
  mark();
  form.addEventListener("submit", async (e) => {
    e.preventDefault();
    const theme = e.submitter.value;
    const res = await fetch(form.action, { method: "POST", body: new URLSearchParams({ theme }), redirect: "manual" });
    if (res.type !== "opaqueredirect") return;
    if (theme === "auto") delete root.dataset.theme;
    else root.dataset.theme = theme;
    mark();
  });
}
