import { test } from "node:test"
import assert from "node:assert/strict"
import { MathState, SETTLE } from "./math.mjs"

const host = () => ({
  dataset: {}, isConnected: true, textContent: "", innerHTML: "", title: "",
  classList: { add() {}, remove() {} }, removeAttribute() {},
})
const wait = (ms) => new Promise((done) => setTimeout(done, ms))

/** A MathState that records its requests; `answer` draws each one. */
function state(limits) {
  const asked = []
  const math = new MathState({}, "", (id, tex) => asked.push({ id, tex }), undefined, limits)
  const answer = () => asked.forEach((a) => math.result(a.id, { use: "svg", svg: `<svg>${a.tex}</svg>` }))
  return { asked, math, answer }
}

test("what is kept is bounded, not what was ever asked", async () => {
  const { asked, math, answer } = state({ count: 4, bytes: 1 << 20 })
  const stays = host()
  math.render(stays, "s", false)
  answer()
  for (let i = 0; i < 6000; i++) {
    const gone = host()
    math.render(gone, `x_${i}`, false)
    math.result(asked.at(-1).id, { use: "svg", svg: "<svg/>" })
    gone.isConnected = false
  }
  await wait(10)
  assert.ok(math.held <= 4, `held ${math.held}`)
  // Still asked, and what the page shows was not forgotten.
  assert.equal(asked.length, 6001)
  const again = host()
  math.render(again, "s", false)
  assert.equal(again.innerHTML, "<svg>s</svg>")
  assert.equal(asked.length, 6001)
})

test("large answers that nothing shows are forgotten", async () => {
  const { asked, math } = state({ count: 100, bytes: 1000 })
  for (const tex of ["a", "b", "c"]) {
    const gone = host()
    math.render(gone, tex, false)
    math.result(asked.at(-1).id, { use: "svg", svg: "x".repeat(600) })
    gone.isConnected = false
  }
  await wait(10)
  assert.equal(math.held, 1)
})

test("a burst of edits asks once, and keeps the old drawing meanwhile", async () => {
  const { asked, math, answer } = state()
  const shown = host()
  math.render(shown, "a", false)
  answer()
  asked.length = 0
  for (const tex of ["ab", "abc", "abcd", "abcde"]) math.render(shown, tex, false)
  assert.equal(shown.innerHTML, "<svg>a</svg>")
  assert.equal(asked.length, 0)
  await wait(SETTLE + 50)
  assert.deepEqual(asked.map((a) => a.tex), ["abcde"])
  answer()
  assert.equal(shown.innerHTML, "<svg>abcde</svg>")
})

test("a redraw asks again for what the page shows, keeping the drawing meanwhile", async () => {
  const { asked, math, answer } = state()
  const shown = host()
  const block = host()
  const gone = host()
  math.render(shown, "x^2", false)
  math.render(block, "typst y", true, "typst")
  math.render(gone, "z", false)
  answer()
  gone.isConnected = false
  math.redraw()
  assert.deepEqual(asked.slice(3).map((a) => a.tex), ["x^2", "typst y"])
  assert.equal(shown.innerHTML, "<svg>x^2</svg>")
  // An answer to a question from before is not taken.
  math.result(asked[0].id, { use: "svg", svg: "<svg>old</svg>" })
  assert.equal(shown.innerHTML, "<svg>x^2</svg>")
  math.result(asked[3].id, { use: "svg", svg: "<svg>new</svg>" })
  assert.equal(shown.innerHTML, "<svg>new</svg>")
})
