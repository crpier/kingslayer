// Match the browser host's 100 ms cap when counting rendered time.
export const frames = (page, ms = 0) => page.evaluate(ms => new Promise((resolve, reject) => {
  let last, elapsed = 0;
  const deadline = setTimeout(() => reject(new Error(`Timed out waiting for ${ms} ms of frames`)), 20_000);
  function frame(now) {
    if (last !== undefined) elapsed += Math.min(now - last, 100);
    if (elapsed >= ms) {
      clearTimeout(deadline);
      resolve();
      return;
    }
    last = now;
    requestAnimationFrame(frame);
  }
  requestAnimationFrame(frame);
}), ms);
