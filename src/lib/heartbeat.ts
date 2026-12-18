export function synchronizeHeartbeat(node: Pick<Element, "getAnimations">): void {
  for (const animation of node.getAnimations()) animation.startTime = 0;
}

export function heartbeatAnimation(node: Element, active: boolean) {
  let frame = 0;
  function schedule() {
    cancelAnimationFrame(frame);
    if (active && !document.hidden) {
      frame = requestAnimationFrame(() => synchronizeHeartbeat(node));
    }
  }
  function onVisibilityChange() {
    if (!document.hidden) schedule();
  }
  document.addEventListener("visibilitychange", onVisibilityChange);
  window.addEventListener("focus", schedule);
  schedule();
  return {
    update(value: boolean) {
      active = value;
      schedule();
    },
    destroy() {
      cancelAnimationFrame(frame);
      document.removeEventListener("visibilitychange", onVisibilityChange);
      window.removeEventListener("focus", schedule);
    },
  };
}
