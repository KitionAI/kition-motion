// An opt-in check that a test waits for the engine's answers: with ENGINE_DELAY_MS=<ms> in the
// environment, every message the editor's engine worker sends arrives that many milliseconds late
// (in order), as on a slow machine; without it nothing changes. Each browser script calls
// `delayEngineReplies(context)` on the contexts it opens.
//   ENGINE_DELAY_MS=40 node tests/canvas.mjs chromium

/** In the page: `Worker`'s messages arrive `globalThis.__engineDelayMs` milliseconds late, in order. */
function lateWorker(ms) {
  const Native = globalThis.Worker
  if (typeof Native !== 'function' || globalThis.__engineDelayMs !== undefined) return
  globalThis.__engineDelayMs = ms
  globalThis.Worker = class DelayedWorker extends Native {
    constructor(...args) {
      super(...args)
      const passed = new WeakSet()
      const waiting = []
      let due = 0
      // Registered first, so it runs before the page's own listeners and its onmessage.
      super.addEventListener('message', (event) => {
        if (passed.has(event) || (!(globalThis.__engineDelayMs > 0) && !waiting.length)) return
        event.stopImmediatePropagation()
        waiting.push(event)
        const now = performance.now()
        due = Math.max(due, now + globalThis.__engineDelayMs)
        setTimeout(() => {
          const first = waiting.shift()
          const late = new MessageEvent('message', { data: first.data, ports: [...first.ports] })
          passed.add(late)
          this.dispatchEvent(late)
        }, due - now)
      })
    }
  }
}

/** Wraps `Worker` in every page and frame of `context` so its messages arrive late. */
export async function delayEngineReplies(context) {
  const delay = Number(process.env.ENGINE_DELAY_MS ?? 0)
  if (!(delay > 0)) return
  await context.addInitScript(lateWorker, delay)
  console.log(`(engine replies delayed by ${delay} ms)`)
}

/** For a step about an answer that comes late: `globalThis.__engineDelayMs = <ms>` in the editor's frame delays its engine from then on. Call it before the page is opened. */
export const engineCanBeSlowed = (page) => page.addInitScript(lateWorker, 0)
