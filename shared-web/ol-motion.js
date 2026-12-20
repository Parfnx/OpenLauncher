/* OpenLauncher Motion & Specular Pointer Beam */
(() => {
  const finePointer = matchMedia("(hover: hover) and (pointer: fine) and (prefers-reduced-motion: no-preference)");
  const glassStates = new Map();
  let activeGlass = null;
  let glassFrame = 0;
  let lastFrameTime = 0;

  function frameGlass(now) {
    glassFrame = 0;
    const elapsed = lastFrameTime ? Math.min(now - lastFrameTime, 40) : 16;
    lastFrameTime = now;
    const shift = 1 - Math.exp(-elapsed / 87);
    const fade = 1 - Math.exp(-elapsed / 133);
    let unsettled = false;

    for (const [pane, light] of glassStates) {
      if (!pane.isConnected) {
        glassStates.delete(pane);
        continue;
      }
      light.x += (light.toX - light.x) * shift;
      light.y += (light.toY - light.y) * shift;
      light.amount += (light.target - light.amount) * fade;

      if (light.target === 0 && light.amount < 0.008) {
        for (const prop of ["--beam-x", "--beam-y", "--beam", "--edge-glint", "--shape-lift"]) {
          pane.style.removeProperty(prop);
        }
        glassStates.delete(pane);
        continue;
      }

      pane.style.setProperty("--beam-x", light.x.toFixed(1) + "px");
      pane.style.setProperty("--beam-y", light.y.toFixed(1) + "px");
      pane.style.setProperty("--beam", (light.amount * 0.28).toFixed(3));
      pane.style.setProperty("--edge-glint", (light.amount * 0.96).toFixed(3));
      pane.style.setProperty("--shape-lift", (light.amount * -3).toFixed(2) + "px");
      unsettled ||=
        Math.abs(light.toX - light.x) > 0.3 ||
        Math.abs(light.toY - light.y) > 0.3 ||
        Math.abs(light.target - light.amount) > 0.006;
    }

    if (unsettled) glassFrame = requestAnimationFrame(frameGlass);
    else lastFrameTime = 0;
  }

  function queueGlass() {
    if (!glassFrame) glassFrame = requestAnimationFrame(frameGlass);
  }

  function releaseGlass() {
    if (!activeGlass) return;
    const state = glassStates.get(activeGlass);
    if (state) state.target = 0;
    activeGlass = null;
    queueGlass();
  }

  document.addEventListener("pointermove", (event) => {
    if (!finePointer.matches || event.pointerType !== "mouse") return;
    const pane = event.target?.closest?.(".glass") || null;
    if (pane !== activeGlass) releaseGlass();
    if (!pane) return;

    const bounds = pane.getBoundingClientRect();
    const x = event.clientX - bounds.left;
    const y = Math.max(0, event.clientY - bounds.top - 13);
    const state = glassStates.get(pane) ?? { x, y, amount: 0 };
    state.toX = x;
    state.toY = y;
    state.target = 1;
    glassStates.set(pane, state);
    activeGlass = pane;
    queueGlass();
  }, { passive: true });

  document.addEventListener("pointerout", (event) => {
    if (activeGlass && event.relatedTarget?.closest?.(".glass") !== activeGlass) {
      releaseGlass();
    }
  }, { passive: true });

  window.addEventListener("blur", releaseGlass);
  finePointer.addEventListener("change", releaseGlass);

  window.__olSetAmbientPaused = (paused) => {
    document.body.classList.toggle("background-paused", Boolean(paused));
  };
})();
