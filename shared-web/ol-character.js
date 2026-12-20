/* OpenLauncher Lightweight Multi-Account Minecraft Character Roamer
   - Foreground: ~30 FPS (33ms)
   - Unfocused / minimized: 15 FPS (66ms)
   - Hidden in tray: paused (0% CPU) */
(() => {
  const PX = 4.8;
  let enabled = true;
  let winVisible = true;
  let winFocused = document.hasFocus();
  let stage = null;
  let rafId = 0;
  let lastTs = 0;
  let lastDraw = 0;
  let activeNick = "";
  let mouseX = 0;
  let mouseY = 0;

  const actors = new Map();

  function buildSteveCanvas() {
    const c = document.createElement("canvas");
    c.width = 64; c.height = 64;
    const g = c.getContext("2d");
    const rect = (rx, ry, rw, rh, col) => { g.fillStyle = col; g.fillRect(rx, ry, rw, rh); };
    rect(0, 0, 32, 16, "#b58362");
    rect(8, 0, 8, 8, "#3e2715");
    rect(0, 8, 8, 3, "#3e2715");
    rect(16, 8, 8, 3, "#3e2715");
    rect(24, 8, 8, 7, "#3e2715");
    rect(8, 8, 8, 2, "#3e2715");
    rect(8, 10, 1, 1, "#3e2715"); rect(15, 10, 1, 1, "#3e2715");
    rect(9, 12, 2, 1, "#ffffff"); rect(10, 12, 1, 1, "#3b48b5");
    rect(13, 12, 2, 1, "#ffffff"); rect(13, 12, 1, 1, "#3b48b5");
    rect(11, 13, 2, 1, "#8d5c40");
    rect(10, 14, 4, 1, "#6b3e28");
    rect(10, 15, 4, 1, "#b58362");
    rect(10, 14, 1, 2, "#593522"); rect(13, 14, 1, 2, "#593522");
    rect(16, 16, 24, 16, "#00a6a6");
    rect(22, 20, 4, 1, "#b58362");
    rect(20, 29, 8, 3, "#008f8f");
    rect(28, 16, 8, 4, "#008282");
    rect(20, 16, 8, 4, "#00b5b5");
    rect(40, 16, 16, 16, "#b58362"); rect(40, 16, 16, 8, "#00a6a6"); rect(44, 16, 4, 4, "#00b5b5");
    rect(32, 48, 16, 16, "#b58362"); rect(32, 48, 16, 8, "#00a6a6"); rect(36, 48, 4, 4, "#00b5b5");
    rect(0, 16, 16, 16, "#3b3e82"); rect(0, 29, 16, 3, "#54545a");
    rect(16, 48, 16, 16, "#3b3e82"); rect(16, 61, 16, 3, "#54545a");
    return c;
  }

  function sliceFace(src, sx, sy, sw, sh, flipX = false, shade = 1) {
    const out = document.createElement("canvas");
    out.width = sw; out.height = sh;
    const ctx = out.getContext("2d");
    ctx.imageSmoothingEnabled = false;
    if (flipX) { ctx.translate(sw, 0); ctx.scale(-1, 1); }
    ctx.drawImage(src, sx, sy, sw, sh, 0, 0, sw, sh);
    if (shade < 1) {
      ctx.globalCompositeOperation = "source-atop";
      ctx.fillStyle = `rgba(0,0,0,${(1 - shade).toFixed(2)})`;
      ctx.fillRect(0, 0, sw, sh);
      ctx.globalCompositeOperation = "source-over";
    }
    return out.toDataURL("image/png");
  }

  function partUvs(src, x0, y0, w, h, d, flip = false) {
    return {
      top: sliceFace(src, x0 + d, y0, w, d, flip, 1.0),
      bottom: sliceFace(src, x0 + d + w, y0, w, d, flip, 0.72),
      right: sliceFace(src, x0, y0 + d, d, h, flip, 0.84),
      front: sliceFace(src, x0 + d, y0 + d, w, h, flip, 1.0),
      left: sliceFace(src, x0 + d + w, y0 + d, d, h, flip, 0.90),
      back: sliceFace(src, x0 + d + w + d, y0 + d, w, h, flip, 0.80),
    };
  }

  function createBox(wUnits, hUnits, dUnits, uvs, opts = {}) {
    const scale = opts.scale || 1;
    const w = wUnits * PX * scale;
    const h = hUnits * PX * scale;
    const d = dUnits * PX * scale;
    const el = document.createElement("div");
    el.className = "ol-box";
    const ox = opts.offsetX ?? -w / 2;
    const oy = opts.offsetY ?? 0;
    el.style.transform = `translate3d(${ox}px, ${oy}px, 0)`;

    const faces = [
      { cls: "front", w, h, tf: `translateZ(${d / 2}px)`, uv: uvs.front },
      { cls: "back", w, h, tf: `rotateY(180deg) translateZ(${d / 2}px)`, uv: uvs.back },
      { cls: "right", w: d, h, tf: `translateX(${-d / 2}px) rotateY(-90deg)`, uv: uvs.right },
      { cls: "left", w: d, h, tf: `translateX(${w - d / 2}px) rotateY(90deg)`, uv: uvs.left },
      { cls: "top", w, h: d, tf: `translateY(${-d / 2}px) rotateX(90deg)`, uv: uvs.top },
      { cls: "bottom", w, h: d, tf: `translateY(${h - d / 2}px) rotateX(-90deg)`, uv: uvs.bottom },
    ];
    for (const f of faces) {
      const fd = document.createElement("div");
      fd.className = `ol-face ${f.cls}`;
      fd.style.width = `${f.w}px`;
      fd.style.height = `${f.h}px`;
      fd.style.transform = f.tf;
      fd.style.backgroundImage = `url(${f.uv})`;
      el.appendChild(fd);
    }
    return el;
  }

  function buildRigForActor(a, skinImg, slimHint) {
    const cv = document.createElement("canvas");
    cv.width = 64; cv.height = 64;
    const ctx = cv.getContext("2d");
    ctx.imageSmoothingEnabled = false;
    let legacy = false;
    if (skinImg) {
      legacy = skinImg.naturalHeight === 32;
      ctx.drawImage(skinImg, 0, 0);
    } else {
      ctx.drawImage(buildSteveCanvas(), 0, 0);
    }
    let slim = Boolean(slimHint);
    if (!legacy && skinImg && !slim) {
      if (ctx.getImageData(54, 20, 1, 1).data[3] === 0) slim = true;
    }
    a.isSlim = slim;
    const armW = slim ? 3 : 4;
    a.rig.replaceChildren();

    a.rig.appendChild(createBox(8, 12, 4, partUvs(cv, 16, 16, 8, 12, 4), { offsetY: -24 * PX }));
    if (!legacy) {
      a.rig.appendChild(createBox(8, 12, 4, partUvs(cv, 16, 32, 8, 12, 4), { offsetY: -24 * PX - 0.5, scale: 1.04 }));
    }

    a.headPivot = document.createElement("div");
    a.headPivot.className = "ol-pivot";
    a.headPivot.style.transform = `translate3d(0, ${-24 * PX}px, 0)`;
    a.headPivot.appendChild(createBox(8, 8, 8, partUvs(cv, 0, 0, 8, 8, 8), { offsetY: -8 * PX }));
    a.headPivot.appendChild(createBox(8, 8, 8, partUvs(cv, 32, 0, 8, 8, 8), { offsetY: -8 * PX - 1.4, scale: 1.08 }));
    a.rig.appendChild(a.headPivot);

    a.rightArmPivot = document.createElement("div");
    a.rightArmPivot.className = "ol-pivot";
    a.rightArmPivot.style.transform = `translate3d(${-(4 + armW / 2) * PX}px, ${-24 * PX}px, 0)`;
    a.rightArmPivot.appendChild(createBox(armW, 12, 4, partUvs(cv, 40, 16, armW, 12, 4), { offsetY: 0 }));
    if (!legacy) {
      a.rightArmPivot.appendChild(createBox(armW, 12, 4, partUvs(cv, 40, 32, armW, 12, 4), { offsetY: -0.5, scale: 1.05 }));
    }
    a.rig.appendChild(a.rightArmPivot);

    a.leftArmPivot = document.createElement("div");
    a.leftArmPivot.className = "ol-pivot";
    a.leftArmPivot.style.transform = `translate3d(${(4 + armW / 2) * PX}px, ${-24 * PX}px, 0)`;
    const leftArmUvs = legacy ? partUvs(cv, 40, 16, armW, 12, 4, true) : partUvs(cv, 32, 48, armW, 12, 4);
    a.leftArmPivot.appendChild(createBox(armW, 12, 4, leftArmUvs, { offsetY: 0 }));
    if (!legacy) {
      a.leftArmPivot.appendChild(createBox(armW, 12, 4, partUvs(cv, 48, 48, armW, 12, 4), { offsetY: -0.5, scale: 1.05 }));
    }
    a.rig.appendChild(a.leftArmPivot);

    a.rightLegPivot = document.createElement("div");
    a.rightLegPivot.className = "ol-pivot";
    a.rightLegPivot.style.transform = `translate3d(${-2 * PX}px, ${-12 * PX}px, 0)`;
    a.rightLegPivot.appendChild(createBox(4, 12, 4, partUvs(cv, 0, 16, 4, 12, 4), { offsetY: 0 }));
    if (!legacy) {
      a.rightLegPivot.appendChild(createBox(4, 12, 4, partUvs(cv, 0, 32, 4, 12, 4), { offsetY: -0.3, scale: 1.04 }));
    }
    a.rig.appendChild(a.rightLegPivot);

    a.leftLegPivot = document.createElement("div");
    a.leftLegPivot.className = "ol-pivot";
    a.leftLegPivot.style.transform = `translate3d(${2 * PX}px, ${-12 * PX}px, 0)`;
    const leftLegUvs = legacy ? partUvs(cv, 0, 16, 4, 12, 4, true) : partUvs(cv, 16, 48, 4, 12, 4);
    a.leftLegPivot.appendChild(createBox(4, 12, 4, leftLegUvs, { offsetY: 0 }));
    if (!legacy) {
      a.leftLegPivot.appendChild(createBox(4, 12, 4, partUvs(cv, 0, 48, 4, 12, 4), { offsetY: -0.3, scale: 1.04 }));
    }
    a.rig.appendChild(a.leftLegPivot);
  }

  function ensureStage() {
    if (stage) return;
    stage = document.createElement("div");
    stage.className = "ol-mascot-stage";
    stage.hidden = !enabled;
    document.body.appendChild(stage);
    document.addEventListener("pointermove", (ev) => {
      mouseX = ev.clientX;
      mouseY = ev.clientY;
    }, { passive: true });
    window.addEventListener("focus", () => { winFocused = true; });
    window.addEventListener("blur", () => { winFocused = false; });
  }

  function pickWalkTarget(a) {
    const pad = 70;
    const maxW = Math.max(220, window.innerWidth - pad * 2 - 80);
    let next = pad + Math.random() * maxW;
    if (Math.abs(next - a.x) < 140) {
      next = a.x < window.innerWidth / 2 ? pad + maxW * 0.78 : pad + maxW * 0.16;
    }
    return next;
  }

  function updateActor(a, dt, now) {
    if (!a.ready) return;
    a.stateTimer += dt;

    let armRX = 0, armRZ = 0;
    let armLX = 0;
    let legRX = 0, legLX = 0;
    let bobY = 0;
    let headPitch = 0, headYaw = 0;
    const breathe = Math.sin(now * 0.0024 + a.seed) * 2.0;

    if (a.state === "enter") {
      const dx = a.targetX - a.x;
      const dir = Math.sign(dx) || 1;
      a.targetYaw = dir > 0 ? 74 : -74;
      const speed = 135;
      if (Math.abs(dx) <= speed * dt) {
        a.x = a.targetX; a.state = "wave"; a.stateTimer = 0;
      } else {
        a.x += dir * speed * dt; a.walkPhase += dt * 9;
      }
      const s = Math.sin(a.walkPhase);
      legRX = s * 32; legLX = -s * 32; armRX = -s * 26; armLX = s * 26;
      bobY = -Math.abs(s) * 3.5;
    } else if (a.state === "wave") {
      // Right arm lifted forward & upward (+146 deg around X) waving outward
      a.targetYaw = -8;
      const wv = Math.sin(a.stateTimer * 10);
      armRX = 146 + wv * 10;
      armRZ = 22 + wv * 18;
      armLX = breathe;
      headPitch = 4 + Math.sin(a.stateTimer * 4) * 2.5;
      headYaw = 8;
      if (a.stateTimer > 2.2) {
        a.state = "walk"; a.stateTimer = 0; a.targetX = pickWalkTarget(a);
      }
    } else if (a.state === "walk") {
      const dx = a.targetX - a.x;
      const dir = Math.sign(dx) || 1;
      a.targetYaw = dir > 0 ? 70 : -70;
      if (Math.abs(dx) <= 78 * dt) {
        a.x = a.targetX; a.state = "idle"; a.stateTimer = 0;
      } else {
        a.x += dir * 78 * dt; a.walkPhase += dt * 7.5;
      }
      const s = Math.sin(a.walkPhase);
      legRX = s * 26; legLX = -s * 26; armRX = -s * 22; armLX = s * 22;
      bobY = -Math.abs(s) * 3;
    } else if (a.state === "idle") {
      a.targetYaw = 10;
      armRX = breathe; armLX = -breathe;
      if (winFocused) {
        headYaw = Math.max(-24, Math.min(24, (mouseX - (a.x + 8 * PX)) * 0.05));
        headPitch = Math.max(-12, Math.min(14, (window.innerHeight - 120 - mouseY) * 0.04));
      }
      if (a.stateTimer > 2.8 + (a.seed % 1.6)) {
        a.state = "walk"; a.stateTimer = 0; a.targetX = pickWalkTarget(a);
      }
    }

    a.yaw += (a.targetYaw - a.yaw) * Math.min(1, dt * 9);
    a.el.style.transform = `translate3d(${a.x.toFixed(1)}px, ${bobY.toFixed(1)}px, 0)`;
    a.rig.style.transform = `rotateX(-6deg) rotateY(${a.yaw.toFixed(1)}deg)`;
    const armW = a.isSlim ? 3 : 4;
    if (a.headPivot) a.headPivot.style.transform = `translate3d(0, ${-24 * PX}px, 0) rotateY(${headYaw.toFixed(1)}deg) rotateX(${headPitch.toFixed(1)}deg)`;
    if (a.rightArmPivot) a.rightArmPivot.style.transform = `translate3d(${-(4 + armW / 2) * PX}px, ${-24 * PX}px, 0) rotateX(${armRX.toFixed(1)}deg) rotateZ(${armRZ.toFixed(1)}deg)`;
    if (a.leftArmPivot) a.leftArmPivot.style.transform = `translate3d(${(4 + armW / 2) * PX}px, ${-24 * PX}px, 0) rotateX(${armLX.toFixed(1)}deg)`;
    if (a.rightLegPivot) a.rightLegPivot.style.transform = `translate3d(${-2 * PX}px, ${-12 * PX}px, 0) rotateX(${legRX.toFixed(1)}deg)`;
    if (a.leftLegPivot) a.leftLegPivot.style.transform = `translate3d(${2 * PX}px, ${-12 * PX}px, 0) rotateX(${legLX.toFixed(1)}deg)`;
  }

  function tick(now) {
    rafId = 0;
    if (!enabled || !winVisible || document.hidden || !stage) return;

    // 30 FPS in foreground, strict 15 FPS when unfocused/backgrounded
    const minInterval = winFocused ? 33 : 66;
    if (lastDraw && now - lastDraw < minInterval) {
      rafId = requestAnimationFrame(tick);
      return;
    }
    lastDraw = now;

    const dt = Math.min(0.1, Math.max(0.001, (now - lastTs) / 1000));
    lastTs = now;

    for (const a of actors.values()) {
      updateActor(a, dt, now);
    }
    if (actors.size > 0) {
      rafId = requestAnimationFrame(tick);
    }
  }

  function ensureLoop() {
    if (!enabled || !winVisible || document.hidden || rafId) return;
    lastTs = performance.now();
    lastDraw = 0;
    rafId = requestAnimationFrame(tick);
  }

  function syncVisibility(visible) {
    winVisible = Boolean(visible) && !document.hidden;
    document.body.classList.toggle("win-hidden", !winVisible);
    if (!winVisible) {
      if (rafId) { cancelAnimationFrame(rafId); rafId = 0; }
    } else if (enabled && actors.size > 0) {
      ensureLoop();
    }
  }
  document.addEventListener("visibilitychange", () => syncVisibility(!document.hidden));
  window.__olSetWindowVisible = syncVisibility;

  function refreshActiveDots() {
    for (const [k, a] of actors) {
      a.activeDot.style.display = k === activeNick.toLowerCase() ? "inline-block" : "none";
    }
  }

  function upsertActor(name, dataUrl, slimHint, delayMs) {
    ensureStage();
    const key = (name || "steve").toLowerCase();
    let a = actors.get(key);
    if (!a) {
      const el = document.createElement("div");
      el.className = "ol-mascot-actor";
      const shadowEl = document.createElement("div");
      shadowEl.className = "ol-mascot-shadow";
      el.appendChild(shadowEl);
      const nameTag = document.createElement("div");
      nameTag.className = "ol-mascot-name";
      const activeDot = document.createElement("span");
      activeDot.className = "ol-mascot-active-dot";
      const nameText = document.createElement("span");
      nameText.textContent = name;
      nameTag.appendChild(activeDot); nameTag.appendChild(nameText);
      el.appendChild(nameTag);
      const rig = document.createElement("div");
      rig.className = "ol-rig";
      el.appendChild(rig);
      stage.appendChild(el);

      a = {
        name, key, el, shadowEl, rig, activeDot,
        ready: false, isSlim: false,
        x: -160, targetX: 200, yaw: 25, targetYaw: 25, walkPhase: 0,
        state: "hidden", stateTimer: 0,
        seed: Math.random() * 10, timer: 0,
      };
      actors.set(key, a);
    }

    refreshActiveDots();
    clearTimeout(a.timer);
    a.timer = setTimeout(() => {
      const finish = (img) => {
        buildRigForActor(a, img, slimHint);
        if (!a.ready || a.state === "hidden") {
          const fromLeft = actors.size % 2 === 1;
          a.x = fromLeft ? -140 : window.innerWidth + 140;
          a.targetX = fromLeft
            ? Math.max(100, Math.min(window.innerWidth * (0.22 + (actors.size * 0.14) % 0.5), window.innerWidth - 180))
            : Math.max(120, Math.min(window.innerWidth * 0.72, window.innerWidth - 160));
          a.state = "enter"; a.stateTimer = 0;
        }
        a.ready = true;
        ensureLoop();
      };
      if (dataUrl) {
        const img = new Image();
        img.onload = () => finish(img);
        img.onerror = () => finish(null);
        img.src = dataUrl;
      } else {
        finish(null);
      }
    }, Math.max(0, delayMs || 0));
  }

  window.__olMascot = {
    spawnWithSkin(name, dataUrl, slim, delayMs) {
      upsertActor(name, dataUrl, slim, delayMs ?? 2000);
    },
    setActive(name) {
      activeNick = name || "";
      refreshActiveDots();
    },
    removeAccount(name) {
      const key = (name || "").toLowerCase();
      const a = actors.get(key);
      if (!a) return;
      clearTimeout(a.timer);
      a.el.remove();
      actors.delete(key);
    },
    setEnabled(flag) {
      enabled = Boolean(flag);
      ensureStage();
      stage.hidden = !enabled;
      if (!enabled && rafId) { cancelAnimationFrame(rafId); rafId = 0; }
      else if (enabled && actors.size > 0) ensureLoop();
    },
  };
})();
