  const local = (e) => {
    const b = canvas.getBoundingClientRect();
    return [e.clientX - b.left, e.clientY - b.top];
  };
  canvas.addEventListener("pointerdown", (e) => {
    canvas.setPointerCapture(e.pointerId);
    drag = { x: e.clientX, y: e.clientY, moved: 0 };
    glide = null;
    lastInput = performance.now();
  });
  canvas.addEventListener("pointermove", (e) => {
    if (!gl) return;
    if (drag) {
      const dx = e.clientX - drag.x, dy = e.clientY - drag.y;
      drag.x = e.clientX; drag.y = e.clientY;
      drag.moved += Math.abs(dx) + Math.abs(dy);
      const k = gl.pxPerRad();
      lon0 -= dx / k;
      lat0 = Math.max(-1.3, Math.min(1.3, lat0 + dy / k));
      lastInput = performance.now();
      wake();
      return;
    }
    const [x, y] = local(e);
    const v = gl.hitAt(x, y);
    const c = v ? null : countryAt(gl.lonLatAt(x, y));
    canvas.style.cursor = v ? "pointer" : "grab";
    if (v || c) {
      const [W] = gl.size();
      tip.textContent = "";
      if (v) tip.append(h("b", "", v.name), h("span", "", [v.place, v.page].filter(Boolean).join(" · ")));
      else tip.append(h("b", "", c.name), h("span", "", `${c.visitors} visits · ${usd.format(c.rev)} revenue · ${usd.format(c.rpv)} per visitor`));
      tip.style.left = Math.min(W - 180, Math.max(4, x + 14)) + "px";
      tip.style.top = Math.max(4, y - 44) + "px";
    }
    tip.hidden = !v && !c;
  });
  canvas.addEventListener("pointerup", (e) => {
    if (!drag) return;
    const click = drag.moved < 5;
    drag = null;
    lastInput = performance.now();
    if (click && gl) {
      const [x, y] = local(e);
      const v = gl.hitAt(x, y);
      if (v) pick(v.id);
      else if (selected) pick("");
    }
    wake();
  });
  canvas.addEventListener("pointercancel", () => { drag = null; });
  canvas.addEventListener("pointerleave", () => { tip.hidden = true; });
  canvas.addEventListener("keydown", (e) => {
    const step = 0.12 / zoom;
    const keys = {
      ArrowLeft: () => (lon0 -= step),
      ArrowRight: () => (lon0 += step),
      ArrowUp: () => (lat0 = Math.min(1.3, lat0 + step)),
      ArrowDown: () => (lat0 = Math.max(-1.3, lat0 - step)),
      "+": () => zoomBy(1.25),
      "=": () => zoomBy(1.25),
      "-": () => zoomBy(0.8),
    };
    if (!keys[e.key]) return;
    e.preventDefault();
    keys[e.key]();
    lastInput = performance.now();
    wake();
  });
  root.querySelector("[data-zoom-in]").addEventListener("click", () => zoomBy(1.25));
  root.querySelector("[data-zoom-out]").addEventListener("click", () => zoomBy(0.8));
  for (const b of root.querySelectorAll("[data-mode]")) {
    b.addEventListener("click", () => {
      mode = b.dataset.mode;
      for (const o of root.querySelectorAll("[data-mode]")) o.setAttribute("aria-pressed", String(o === b));
      legend();
      lists();
      gl?.paint();
    });
  }

  const legend = () => {
    root.querySelector(".gl-legend span").textContent =
      (mode === "revenue" ? "Shaded by revenue per visitor, " : "Shaded by visits, ") + data.label.toLowerCase();
    root.querySelector(".gl-legend i").className = mode === "revenue" ? "rev" : "";
    const [lo, hi] = root.querySelectorAll(".gl-legend b");
    const max = shade().max;
    lo.textContent = mode === "revenue" ? usd.format(0) : "0";
    hi.textContent = mode === "revenue" ? usd.format(max) : String(max);
  };

  const pick = (id) => {
    selected = id;
    const p = placed.find((x) => x?.v.id === id);
    if (p) goTo(p.lon, p.lat);
    if (id && data.journeys[id]) startReplay(id);
    else stopReplay();
    lists();
    gl?.markers();
  };

  const locate = (id) => {
    const v = data.visitors.find((x) => x.id === id);
    const pay = data.payments.find((x) => x.vid === id);
    const cc = v?.cc || pay?.cc;
    return { cc, pt: cc && outline?.pts[cc], who: v || pay, pay };
  };

  const STEP = { from: "Arrived from ", page: "Viewed ", goal: "Reached ", left: "Left for ", pay: "Paid " };
  const startReplay = (id) => {
    stopReplay();
    const where = locate(id);
    const steps = data.journeys[id];
    if (!steps || !where.who) return;
    if (where.pt) goTo(where.pt[0], where.pt[1]);
    replayBox.textContent = "";
    const head = h("div", "gl-rh");
    const av = h("span", "av");
    av.innerHTML = data.faces[where.who.face];
    const title = h("div", "gl-rt");
    title.append(h("b", "", where.who.name), h("span", "dim", where.who.place || "Journey"));
    const close = h("button", "gl-x", "Close");
    close.type = "button";
    close.addEventListener("click", () => pick(""));
    head.append(av, title, close);
    const ol = h("ol", "gl-steps");
    const items = steps.map(([k, label]) => {
      const li = h("li", k);
      li.append(h("span", "", STEP[k] || ""), h("b", "", label));
      ol.append(li);
      return li;
    });
    replayBox.append(head, ol);
    replayBox.hidden = false;
    replay = { id, i: -1, timer: 0 };
    const show = (i) => items.forEach((li, j) => {
      li.classList.toggle("done", j < i);
      li.classList.toggle("now", j === i);
      li.classList.toggle("todo", j > i);
    });
    const payLabel = (s) => s[1] + (where.pay?.src ? " · " + where.pay.src : "");
    const advance = () => {
      replay.i++;
      show(replay.i);
      const step = steps[replay.i];
      items[replay.i]?.scrollIntoView({ block: "nearest" });
      if (step?.[0] === "pay" && where.cc) burst(where.cc, payLabel(step));
      if (replay.i >= steps.length - 1) {
        clearInterval(replay.timer);
        replay.timer = 0;
      }
    };
    if (reduce.matches) {
      show(steps.length);
      const last = steps.at(-1);
      if (last?.[0] === "pay" && where.cc) burst(where.cc, payLabel(last));
      return;
    }
    show(-1);
    replay.timer = setInterval(advance, 1000);
    setTimeout(advance, 600);
  };
  const stopReplay = () => {
    if (replay) clearInterval(replay.timer);
    replay = null;
    replayBox.hidden = true;
  };

  const top = (items, n) => {
    const m = new Map();
    for (const x of items) if (x) m.set(x, (m.get(x) || 0) + 1);
    return [...m].sort((a, b) => b[1] - a[1]).slice(0, n);
  };
  const block = (title, rows) => {
    const sec = h("section", "gl-blk");
    sec.append(h("h3", "", title));
    if (!rows.length) sec.append(h("p", "dim", "Nothing yet"));
    for (const [name, val] of rows) {
      const r = h("div", "gl-kv");
      r.append(h("span", "", name), h("b", "", String(val)));
      sec.append(r);
    }
    return sec;
  };

  const lists = () => {
    const live = root.querySelector("#gl-live");
    live.textContent = "";
    root.querySelector("#gl-count").textContent = data.online ? `${data.online} on the site now` : "Nobody on the site right now";
    root.querySelector(".gl-sum").textContent = `${data.visitors.length} visitors shown on the globe`;
    const last = data.last;
    idleNote.hidden = data.visitors.length > 0 || !last;
    if (last) idleNote.textContent = `Last visitor: ${last.name}${last.place ? " from " + last.place : ""}, ${last.ago}.`;
    if (!data.visitors.length) live.append(h("p", "gl-empty dim", "Visitors appear here the second they land on your site."));
    for (const v of data.visitors.slice(0, 12)) {
      const row = h("button", "gl-row" + (v.id === selected ? " on" : ""));
      row.type = "button";
      const av = h("span", "av");
      av.innerHTML = data.faces[v.face];
      const who = h("span", "gl-who");
      who.append(h("b", "", v.name), h("span", "dim", [v.place, v.page].filter(Boolean).join(" · ")));
      row.append(av, who);
      if (v.paid) row.append(h("span", "gl-tag", v.spent ? "Customer " + v.spent : "Customer"));
      row.addEventListener("click", () => pick(v.id === selected ? "" : v.id));
      live.append(row);
    }
    const places = root.querySelector("#gl-places");
    places.textContent = "";
    const topRows = data.countries.slice().sort((a, b) => b.visitors - a.visitors).slice(0, 5).map((c) => [c.name, `${c.visitors} · ${usd.format(c.rpv)}`]);
    const over = root.querySelector(".gl-top");
    over.textContent = "";
    for (const [name, val] of topRows) over.append(h("div", "gl-kv", name), h("b", "", val));
    if (mode === "revenue") {
      const rows = data.countries.filter((c) => c.rpv > 0).sort((a, b) => b.rpv - a.rpv).slice(0, 4).map((c) => [c.name, usd.format(c.rpv)]);
      places.append(block("Revenue per visitor", rows));
    } else {
      places.append(block("Top countries", topRows));
    }
    places.append(block("Sources", top(data.visitors.map((v) => v.src), 4)), block("Devices", top(data.visitors.map((v) => v.dev), 3)));

    const feed = root.querySelector("#gl-pays");
    feed.textContent = "";
    if (!data.payments.length) feed.append(h("p", "gl-empty dim", "Payments show up here as they land."));
    for (const p of data.payments.slice(0, 8)) {
      const row = h("button", "gl-row gl-pay");
      row.type = "button";
      const av = h("span", "av");
      av.innerHTML = data.faces[p.face];
      const who = h("span", "gl-who");
      who.append(h("b", "", p.name), h("span", "dim", [p.src, p.place, p.ago].filter(Boolean).join(" · ")));
      row.append(av, who, h("span", "gl-amt", p.amt));
      row.addEventListener("click", () => {
        if (p.vid && data.journeys[p.vid]) {
          selected = p.vid;
          startReplay(p.vid);
          lists();
          gl?.markers();
        } else {
          const pt = outline?.pts[p.cc];
          if (pt) goTo(pt[0], pt[1]);
          burst(p.cc, p.amt + (p.src ? " · " + p.src : ""), 0, false, p.at);
        }
      });
      feed.append(row);
    }
  };

  const apply = (next, first) => {
    data = next;
    place();
    const fresh = data.payments.filter((p) => !seenPays.has(p.id));
    data.payments.forEach((p) => seenPays.add(p.id));
    const show = first ? fresh.slice(0, 2) : fresh.slice(0, 4);
    show.forEach((p, i) => burst(p.cc, p.amt + (p.src ? " · " + p.src : ""), i * 500, false, p.at));
    const arrived = first ? [] : data.visitors.filter((v) => !seenVis.has(v.id));
    data.visitors.forEach((v) => seenVis.add(v.id));
    if (!reduce.matches) arrived.slice(0, 4).forEach((v, i) => burst(v.cc, [v.name, v.place].filter(Boolean).join(" · "), i * 400, true, v.at));
    if (first) {
      const best = data.countries.reduce((a, c) => (c.visitors > (a?.visitors || 0) ? c : a), null);
      const pt = (best && outline?.pts[best.cc]) || lastPt();
      if (pt) {
        lon0 = pt[0] * RAD;
        lat0 = Math.max(-1.2, Math.min(1.2, pt[1] * RAD * 0.8));
      }
    }
    const quiet = !drag && !selected && !replay && performance.now() - lastInput > 4000;
    if (show[0] && (first || quiet)) {
      const pt = outline?.pts[show[0].cc];
      if (pt) goTo(pt[0], pt[1]);
    }
    legend();
    lists();
    gl?.paint();
    gl?.markers();
  };

  let fetching = false;
  document.addEventListener("live", (e) => {
    e.preventDefault();
    if (fetching) return;
    fetching = true;
    fetch(location.pathname.replace(/\/$/, "") + "/data" + location.search, { headers: { accept: "application/json" } })
      .then((r) => (r.ok ? r.json() : Promise.reject()))
      .then((d) => apply(d, false))
      .catch(() => {})
      .finally(() => { fetching = false; });
  });

  const recolor = () => {
    readColors();
    gl?.paint();
  };
  matchMedia("(prefers-color-scheme: dark)").addEventListener("change", recolor);
  new MutationObserver(recolor).observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme"] });
  reduce.addEventListener("change", wake);
  document.addEventListener("fullscreenchange", recolor);
  const full = root.querySelector("[data-full]");
  if (document.fullscreenEnabled) {
    full.hidden = false;
    full.addEventListener("click", () => (fsOn() ? document.exitFullscreen() : main.requestFullscreen()));
  }

  readColors();
  canvas.style.cursor = "grab";
  lists();
  legend();
  Promise.all([fetch(root.dataset.outline).then((r) => r.json()), init3d()])
    .then(([o]) => {
      prepare(o);
      apply(data, true);
    })
    .catch(flat);
})();
