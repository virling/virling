(() => {
  const root = document.getElementById("globe-root");
  if (!root) return;
  const canvas = root.querySelector("canvas");
  const tip = root.querySelector(".gl-tip");
  const replayBox = root.querySelector(".gl-replay");
  const idleNote = root.querySelector(".gl-idle");
  const chips = root.querySelector(".gl-chips");
  const reduce = matchMedia("(prefers-reduced-motion: reduce)");
  const RAD = Math.PI / 180;
  const usd = new Intl.NumberFormat("en-US", { style: "currency", currency: "USD" });

  let data = JSON.parse(document.getElementById("globe-data").textContent);
  let outline = null;
  let lon0 = 10 * RAD, lat0 = 22 * RAD, zoom = 1;
  let mode = "visits";
  let selected = "";
  let glide = null;
  let drag = null;
  let lastInput = 0;
  let onscreen = true;
  let replay = null;
  let gl = null;
  let placed = [];
  const seenPays = new Set();
  const seenVis = new Set();
  const main = root.querySelector(".gl-main");
  const fsOn = () => document.fullscreenElement === main;
  const colors = {};

  const h = (tag, cls, text) => {
    const el = document.createElement(tag);
    if (cls) el.className = cls;
    if (text != null) el.textContent = text;
    return el;
  };
  const readColors = () => {
    const s = getComputedStyle(main);
    for (const n of ["soft", "rule", "rule-2", "paper", "ink", "ink-3", "visitors", "revenue", "sans"]) {
      colors[n] = s.getPropertyValue("--" + n).trim();
    }
  };
  const wake = () => gl?.wake();

  const prepare = (o) => {
    outline = { pts: o.pts, shapes: [] };
    for (const [cc, rings] of o.shapes) {
      const out = [];
      for (const flat of rings) {
        const n = flat.length / 2;
        const lon = new Float32Array(n), lat = new Float32Array(n);
        let x = 0, y = 0;
        for (let i = 0; i < n; i++) {
          x += flat[i * 2]; y += flat[i * 2 + 1];
          lat[i] = y / 10;
          const l = x / 10;
          lon[i] = i && Math.abs(l - lon[i - 1]) > 180 ? l + (l < lon[i - 1] ? 360 : -360) : l;
        }
        let a = 1e9, b = -1e9, c = 1e9, d = -1e9;
        for (let i = 0; i < n; i++) {
          if (lon[i] < a) a = lon[i];
          if (lon[i] > b) b = lon[i];
          if (lat[i] < c) c = lat[i];
          if (lat[i] > d) d = lat[i];
        }
        out.push({ n, lon, lat, box: [a, b, c, d] });
      }
      outline.shapes.push({ cc, rings: out });
    }
  };

  const place = () => {
    const seen = new Map();
    placed = data.visitors.map((v) => {
      if (v.at) return { v, lon: v.at[1], lat: v.at[0] };
      const pt = outline?.pts[v.cc];
      if (!pt) return null;
      const k = seen.get(v.cc) || 0;
      seen.set(v.cc, k + 1);
      const rr = 1.4 * Math.sqrt(k), a = k * 2.4;
      const lat = pt[1] + rr * Math.sin(a);
      return { v, lon: pt[0] + (rr * Math.cos(a)) / Math.max(Math.cos(lat * RAD), 0.3), lat };
    });
  };

  const lastPt = () => {
    const l = data.last;
    return l && (l.at ? [l.at[1], l.at[0]] : outline?.pts[l.cc]);
  };

  const inside = (g, lo, la) => {
    for (const off of [-360, 0, 360]) {
      const x = lo + off;
      if (x < g.box[0] || x > g.box[1] || la < g.box[2] || la > g.box[3]) continue;
      let in_ = false;
      for (let i = 0, j = g.n - 1; i < g.n; j = i++) {
        const xi = g.lon[i], yi = g.lat[i], xj = g.lon[j], yj = g.lat[j];
        if (yi > la !== yj > la && x < ((xj - xi) * (la - yi)) / (yj - yi) + xi) in_ = !in_;
      }
      if (in_) return true;
    }
    return false;
  };
  const countryAt = (ll) => {
    if (!ll || !outline) return null;
    const by = new Map(data.countries.map((c) => [c.cc, c]));
    for (const s of outline.shapes) {
      if (by.has(s.cc) && s.rings.some((g) => inside(g, ll[0], ll[1]))) return by.get(s.cc);
    }
    return null;
  };

  const shade = () => {
    const by = new Map();
    let max = 0;
    for (const c of data.countries) {
      const val = mode === "revenue" ? c.rpv : c.visitors;
      if (val > 0) by.set(c.cc, val);
      if (val > max) max = val;
    }
    return { by, max };
  };

  const goTo = (lon, lat) => {
    const to = { lon: lon * RAD, lat: Math.max(-1.2, Math.min(1.2, lat * RAD * 0.8)) };
    if (reduce.matches) {
      lon0 = to.lon; lat0 = to.lat;
      return wake();
    }
    let d = to.lon - lon0;
    while (d > Math.PI) d -= 2 * Math.PI;
    while (d < -Math.PI) d += 2 * Math.PI;
    glide = { t0: performance.now(), from: { lon: lon0, lat: lat0 }, dl: d, dp: to.lat - lat0 };
    wake();
  };
  const burst = (cc, label, delay = 0, visitor = false, at = null) => {
    const pt = at ? [at[1], at[0]] : outline?.pts[cc];
    if (pt) gl?.burst(pt, label, performance.now() + delay, visitor);
  };
  const zoomBy = (k) => {
    zoom = Math.max(0.8, Math.min(3, zoom * k));
    wake();
  };

  // The globe is three.js, loaded only on this page. Without WebGL the lists stay and the globe is left out.
  const flat = () => {
    root.classList.add("gl-flat");
    gl = null;
  };
  const init3d = async () => {
    const THREE = await import(root.dataset.three);
    const renderer = new THREE.WebGLRenderer({ canvas, antialias: true, alpha: true, powerPreference: "low-power" });
    canvas.addEventListener("webglcontextlost", (e) => { e.preventDefault(); flat(); });
    const scene = new THREE.Scene();
    const cam = new THREE.OrthographicCamera(-1, 1, 1, -1, 0.1, 20);
    cam.position.z = 6;
    const globe = new THREE.Group();
    scene.add(globe);

    const TW = 2048, TH = 1024;
    const tc = document.createElement("canvas");
    tc.width = TW; tc.height = TH;
    const t2 = tc.getContext("2d");
    const tex = new THREE.CanvasTexture(tc);
    tex.colorSpace = THREE.SRGBColorSpace;
    tex.anisotropy = Math.min(8, renderer.capabilities.getMaxAnisotropy());
    const ball = new THREE.Mesh(new THREE.SphereGeometry(1, 96, 64), new THREE.MeshBasicMaterial({ map: tex }));
    globe.add(ball);
    const rim = new THREE.Mesh(new THREE.RingGeometry(0.995, 1.005, 160), new THREE.MeshBasicMaterial({ color: 0xffffff, transparent: true }));
    rim.position.z = 1.2;
    scene.add(rim);
    // Earth look in full screen: a blue halo behind the globe and a darker limb in front.
    const radial = (stops, z, order) => {
      const c = document.createElement("canvas");
      c.width = c.height = 512;
      const x = c.getContext("2d");
      const g = x.createRadialGradient(256, 256, 0, 256, 256, 256);
      for (const [o, col] of stops) g.addColorStop(o, col);
      x.fillStyle = g;
      x.fillRect(0, 0, 512, 512);
      const t = new THREE.CanvasTexture(c);
      t.colorSpace = THREE.SRGBColorSpace;
      const m = new THREE.Mesh(new THREE.PlaneGeometry(2.6, 2.6), new THREE.MeshBasicMaterial({ map: t, transparent: true, depthWrite: false }));
      m.position.z = z;
      m.renderOrder = order;
      m.visible = false;
      scene.add(m);
      return m;
    };
    const halo = radial([[0, "rgba(0,0,0,0)"], [0.74, "rgba(120,190,255,.8)"], [0.79, "rgba(80,150,255,.4)"], [0.9, "rgba(50,100,230,.1)"], [1, "rgba(0,0,0,0)"]], -2, -2);
    const limb = radial([[0, "rgba(0,0,0,0)"], [0.5, "rgba(0,0,0,0)"], [0.76, "rgba(2,8,20,.62)"], [0.7695, "rgba(2,8,20,.62)"], [0.77, "rgba(0,0,0,0)"], [1, "rgba(0,0,0,0)"]], 1.3, -1);

    const vec = (lon, lat) => {
      const la = lat * RAD, lo = lon * RAD;
      return new THREE.Vector3(Math.cos(la) * Math.cos(lo), Math.sin(la), -Math.cos(la) * Math.sin(lo));
    };
    const px = (lon) => ((lon + 180) / 360) * TW;
    const py = (lat) => ((90 - lat) / 180) * TH;

    const isDark = () => {
      const t = document.documentElement.dataset.theme;
      return t ? t === "dark" : matchMedia("(prefers-color-scheme: dark)").matches;
    };

    const paint = () => {
      const fs = fsOn();
      const dark = isDark();
      t2.globalAlpha = 1;
      const ramp = (stops) => {
        const g = t2.createLinearGradient(0, 0, 0, TH);
        for (const [la, c] of stops) g.addColorStop((90 - la) / 180, c);
        return g;
      };
      t2.fillStyle = fs ? ramp([[90, "#0a2442"], [40, "#0c3f70"], [0, "#0e5088"], [-40, "#0c3f70"], [-90, "#0a2442"]]) : dark ? "#102a40" : "#cfe5f3";
      t2.fillRect(0, 0, TW, TH);
      halo.visible = limb.visible = fs;
      rim.visible = !fs;
      if (!fs) {
        t2.strokeStyle = colors["rule-2"];
        t2.lineWidth = 2;
        t2.beginPath();
        for (let lo = -150; lo <= 180; lo += 30) { t2.moveTo(px(lo), 0); t2.lineTo(px(lo), TH); }
        for (let la = -60; la <= 60; la += 30) { t2.moveTo(0, py(la)); t2.lineTo(TW, py(la)); }
        t2.stroke();
      }
      if (outline) {
        const trace = (s, off) => {
          t2.beginPath();
          for (const g of s.rings) {
            for (let i = 0; i < g.n; i++) {
              const x = px(g.lon[i]) + off, y = py(g.lat[i]);
              if (i) t2.lineTo(x, y); else t2.moveTo(x, y);
            }
            t2.closePath();
          }
        };
        const land = fs && ramp([[90, "#e4ecf0"], [72, "#8d9b86"], [55, "#38623c"], [36, "#8e8c5c"], [24, "#b09a62"], [10, "#3f6c3b"], [0, "#2b5b34"], [-10, "#3f6c3b"], [-24, "#a58b55"], [-40, "#4a6b3d"], [-58, "#a9b8b0"], [-90, "#eef3f6"]]);
        if (fs) {
          t2.shadowColor = "rgba(90,190,240,.9)";
          t2.shadowBlur = 18;
          t2.fillStyle = "#2f86bd";
          for (const s of outline.shapes) for (const off of [-TW, 0, TW]) { trace(s, off); t2.fill(); }
          t2.shadowBlur = 0;
        }
        const { by, max } = shade();
        const accent = mode === "revenue" ? colors.revenue : colors.visitors;
        t2.lineWidth = 1.4;
        t2.strokeStyle = fs ? "rgba(255,255,255,.25)" : colors.paper;
        for (const s of outline.shapes) {
          const val = by.get(s.cc);
          for (const off of [-TW, 0, TW]) {
            trace(s, off);
            t2.globalAlpha = 1;
            t2.fillStyle = fs ? land : dark ? "#2c4a3a" : "#d9e8c8";
            t2.fill();
            if (val) {
              t2.globalAlpha = (fs ? 0.5 : 0.18) + (fs ? 0.4 : 0.62) * Math.sqrt(val / max);
              t2.fillStyle = accent;
              t2.fill();
            }
            t2.globalAlpha = 1;
            t2.stroke();
          }
        }
      }
      tex.needsUpdate = true;
      rim.material.color.set(colors.rule);
    };

    // Visitors are sprites carrying their animal face.
    const faces = new Map();
    const faceImg = (i) => {
      const svg = data.faces[i];
      let img = faces.get(svg);
      if (!img) {
        img = new Image();
        img.onload = () => markers();
        img.src = "data:image/svg+xml;charset=utf-8," + encodeURIComponent(svg.replace("<svg ", '<svg xmlns="http://www.w3.org/2000/svg" width="40" height="40" '));
        faces.set(svg, img);
      }
      return img;
    };
    const avatar = (v, on) => {
      const c = document.createElement("canvas");
      c.width = c.height = 96;
      const x = c.getContext("2d");
      x.beginPath();
      x.arc(48, 48, 46, 0, 2 * Math.PI);
      x.fillStyle = on ? colors.visitors : v.paid ? colors.revenue : colors.paper;
      x.fill();
      x.beginPath();
      x.arc(48, 48, 39, 0, 2 * Math.PI);
      x.clip();
      const img = faceImg(v.face);
      if (img.complete && img.naturalWidth) x.drawImage(img, 9, 9, 78, 78);
      const t = new THREE.CanvasTexture(c);
      t.colorSpace = THREE.SRGBColorSpace;
      return t;
    };
    let sprites = [];
    const markers = () => {
      for (const s of sprites) {
        globe.remove(s.sprite);
        s.sprite.material.map.dispose();
        s.sprite.material.dispose();
      }
      sprites = [];
      for (const p of placed) {
        if (!p) continue;
        const sprite = new THREE.Sprite(new THREE.SpriteMaterial({ map: avatar(p.v, p.v.id === selected), transparent: true }));
        const n = vec(p.lon, p.lat);
        sprite.position.copy(n).multiplyScalar(1.02);
        globe.add(sprite);
        sprites.push({ sprite, n, v: p.v });
      }
      wake();
    };

    // Rings pulse where a payment lands; while the site is idle one soft ring marks where the last visitor was.
    const ringGeo = new THREE.RingGeometry(0.9, 1, 64);
    const dotGeo = new THREE.CircleGeometry(1, 20);
    const bursts = [];
    const flatZ = new THREE.Vector3(0, 0, 1);
    const mkRing = (n, color) => {
      const m = new THREE.Mesh(ringGeo, new THREE.MeshBasicMaterial({ color, transparent: true, depthWrite: false, side: THREE.DoubleSide }));
      m.position.copy(n).multiplyScalar(1.006);
      m.quaternion.setFromUnitVectors(flatZ, n);
      m.visible = false;
      globe.add(m);
      return m;
    };
    const drop = (b) => {
      for (const m of b.meshes) {
        globe.remove(m);
        m.material.dispose();
      }
      b.chip?.remove();
    };
    const still = () => reduce.matches;
    let W = 1, H = 1;
    const tmp = new THREE.Vector3();
    const toScreen = (n) => {
      tmp.copy(n).applyMatrix4(globe.matrixWorld);
      const facing = tmp.z;
      tmp.project(cam);
      return { x: (tmp.x * 0.5 + 0.5) * W, y: (-tmp.y * 0.5 + 0.5) * H, facing };
    };
    const addBurst = (pt, label, t0, visitor) => {
      if (still()) bursts.splice(0).forEach(drop);
      const n = vec(pt[0], pt[1]);
      const c = visitor ? colors.visitors : colors.revenue;
      const b = { n, t0, idle: false, visitor, meshes: [mkRing(n, c), mkRing(n, c)] };
      const dot = new THREE.Mesh(dotGeo, new THREE.MeshBasicMaterial({ color: c, transparent: true, depthWrite: false }));
      dot.position.copy(n).multiplyScalar(1.008);
      dot.quaternion.copy(b.meshes[0].quaternion);
      dot.scale.setScalar(0.012);
      dot.visible = false;
      globe.add(dot);
      b.meshes.push(dot);
      b.chip = h("div", visitor ? "gl-chip v" : "gl-chip pay", label);
      chips.append(b.chip);
      bursts.push(b);
      wake();
    };
    let nextAmbient = 0;
    const idling = () => !data.visitors.length && data.last && !still() && onscreen && outline && !document.hidden;
    const ambient = (now) => {
      const pt = idling() && lastPt();
      if (!pt || now < nextAmbient || bursts.some((b) => b.idle)) return;
      const n = vec(pt[0], pt[1]);
      bursts.push({ n, t0: now, idle: true, meshes: [mkRing(n, colors.visitors), mkRing(n, colors.visitors)] });
      nextAmbient = now + 4200;
    };

    const resize = () => {
      const box = canvas.parentElement.getBoundingClientRect();
      W = Math.max(1, box.width);
      H = Math.max(1, box.height);
      renderer.setPixelRatio(Math.min(2, window.devicePixelRatio || 1));
      renderer.setSize(W, H, false);
      wake();
    };
    const half = () => 1.12 / zoom;
    const view = () => {
      const a = W / H;
      const [hw, hh] = a >= 1 ? [half() * a, half()] : [half(), half() / a];
      Object.assign(cam, { left: -hw, right: hw, top: hh, bottom: -hh });
      cam.updateProjectionMatrix();
      globe.rotation.set(lat0, -Math.PI / 2 - lon0, 0);
      globe.updateMatrixWorld(true);
      return (2 * hh) / H;
    };

    const spinning = (ts) =>
      !still() && onscreen && !document.hidden && !drag && !replay && !selected && ts - lastInput > 2500;
    let raf = 0, lastTs = 0;
    const frame = (ts) => {
      raf = 0;
      const dt = Math.min(64, ts - lastTs || 16);
      lastTs = ts;
      if (glide) {
        const t = Math.min(1, (ts - glide.t0) / 1100);
        const e = t * t * (3 - 2 * t);
        lon0 = glide.from.lon + glide.dl * e;
        lat0 = glide.from.lat + glide.dp * e;
        if (t >= 1) glide = null;
      } else if (spinning(ts)) {
        lon0 += dt * (data.visitors.length ? 0.00007 : 0.00004);
      }
      ambient(ts);
      const upp = view();
      const k = 26 * upp * Math.min(1.5, Math.sqrt(zoom));
      for (const s of sprites) {
        s.sprite.scale.setScalar((s.v.id === selected ? 1.2 : 1) * k);
        const f = toScreen(s.n).facing;
        s.sprite.material.opacity = Math.max(0, Math.min(1, f * 5));
        s.sprite.visible = f > 0.02;
      }
      for (let i = bursts.length - 1; i >= 0; i--) {
        const b = bursts[i];
        const age = ts - b.t0;
        const life = b.idle ? 4600 : 8000;
        if (!still() && age > life) {
          drop(b);
          bursts.splice(i, 1);
          continue;
        }
        const [r1, r2, dot] = b.meshes;
        const s = toScreen(b.n);
        const vis = age >= 0 && s.facing > 0.03;
        const edge = Math.min(1, s.facing * 4);
        const ring = (m, t, a) => {
          m.visible = vis && t > 0 && t < 1;
          if (!m.visible) return;
          m.scale.setScalar((b.idle ? 0.1 : b.visitor ? 0.07 : 0.15) * (1 - Math.pow(1 - t, 2)) + 0.012);
          m.material.opacity = a * (1 - t) * edge;
        };
        if (still() && !b.idle) {
          r1.visible = vis;
          r1.scale.setScalar(0.03);
          r1.material.opacity = 0.9 * edge;
          r2.visible = false;
        } else {
          const d = b.idle ? 3400 : 2400;
          ring(r1, age / d, b.idle ? 0.45 : 0.85);
          ring(r2, (age - 800) / d, b.idle ? 0.3 : 0.85);
        }
        const fade = still() ? 1 : Math.min(1, Math.max(0, (life - age) / 1000));
        if (dot) {
          dot.visible = vis;
          dot.material.opacity = fade * edge;
        }
        if (b.chip) {
          const show = vis && fade > 0;
          b.chip.style.display = show ? "" : "none";
          if (show) {
            b.chip.style.opacity = fade * edge;
            const w = b.chip.offsetWidth;
            const left = s.x + 12 + w > W - 4 ? s.x - 12 - w : s.x + 12;
            b.chip.style.transform = `translate(${left}px, ${s.y - 12}px)`;
          }
        }
      }
      renderer.render(scene, cam);
      if (glide || spinning(ts) || drag || (!still() && bursts.length) || idling()) wake();
      else lastTs = 0;
    };

    const ray = new THREE.Raycaster();
    const ndc = new THREE.Vector2();
    const hitAt = (x, y) => {
      view();
      let best = null, bd = Infinity;
      for (const s of sprites) {
        const p = toScreen(s.n);
        if (p.facing < 0.1) continue;
        const d = Math.hypot(p.x - x, p.y - y);
        if (d <= 17 && d < bd) {
          best = s.v;
          bd = d;
        }
      }
      return best;
    };

    gl = {
      wake: () => { if (!raf) raf = requestAnimationFrame(frame); },
      burst: addBurst,
      markers,
      paint: () => { paint(); gl.wake(); },
      hitAt,
      lonLatAt: (x, y) => {
        view();
        ndc.set((x / W) * 2 - 1, -(y / H) * 2 + 1);
        ray.setFromCamera(ndc, cam);
        const hit = ray.intersectObject(ball)[0];
        if (!hit) return null;
        const p = globe.worldToLocal(hit.point.clone());
        return [Math.atan2(-p.z, p.x) / RAD, Math.asin(Math.max(-1, Math.min(1, p.y))) / RAD];
      },
      size: () => [W, H],
      pxPerRad: () => H / (2 * half()),
    };
    new ResizeObserver(resize).observe(canvas.parentElement);
    new IntersectionObserver((e) => { onscreen = e[0].isIntersecting; wake(); }).observe(canvas);
    resize();
    paint();
  };

