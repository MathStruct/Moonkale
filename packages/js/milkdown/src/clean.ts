// Markdown clean-up for what the rich view reports (Prompt26). No imports, so
// it can be tested on its own: `node --test test/clean.test.mjs` after building it.

const BR_LINE = /^[ \t]*<br[ \t]*\/?>[ \t]*$/i
const FENCE = /^[ \t]{0,3}(`{3,}|~{3,})/

/**
 * Milkdown's CommonMark preset writes every empty paragraph as a `<br />`
 * line so blank lines survive a round trip (`remarkPreserveEmptyLinePlugin`).
 * Moonkale's files should not fill up with them (Prompt26): outside fenced
 * code, drop lines that are only `<br />` and let runs of blank lines
 * collapse to one, which is all markdown distinguishes anyway. The plugin
 * stays registered so files that already contain such lines still open
 * without showing them.
 */
export function dropEmptyLineBreaks(md: string): string {
  const out: string[] = []
  let fence: string | null = null
  let blank = false
  for (const line of md.split("\n")) {
    if (fence) {
      out.push(line)
      const m = FENCE.exec(line)
      if (m && m[1][0] === fence[0] && m[1].length >= fence.length && line.trim() === m[1]) fence = null
      continue
    }
    const open = FENCE.exec(line)
    if (open) { fence = open[1]; blank = false; out.push(line); continue }
    if (BR_LINE.test(line)) continue
    const isBlank = line.trim() === ""
    if (isBlank && blank) continue
    blank = isBlank
    out.push(line)
  }
  return out.join("\n")
}

// The language marker of a formula block (`$$typst`, ```` ```math typst ````)
// stands where Milkdown keeps nothing, so it would be lost on save. In the view
// it is moved: to the block's first line, and into the fence's language.
const MATH_OPEN = /^((?:[ \t]*>)*[ \t]*)\$\$typst[ \t]*$/
const MATH_FENCE = /^((?:[ \t]*>)*[ \t]*(?:`{3,}|~{3,}))[ \t]*math[ \t]+typst[ \t]*$/
const BODY_MARK = /^((?:[ \t]*>)*[ \t]*)typst[ \t]*$/
const BLOCK_OPEN = /^((?:[ \t]*>)*[ \t]*)\$\$[ \t]*$/
const MOVED_FENCE = /^((?:[ \t]*>)*[ \t]*(?:`{3,}|~{3,}))math-typst[ \t]*$/

/** Each line of `md` outside fenced code, with its neighbours, through `change`. */
function outsideFences(md: string, change: (lines: string[], i: number, out: string[]) => number): string {
  const lines = md.split("\n")
  const out: string[] = []
  let fence: string | null = null
  for (let i = 0; i < lines.length; i++) {
    const line = lines[i]
    const inner = line.replace(/^(?:[ \t]*>)*[ \t]*/, "")
    if (fence) {
      out.push(line)
      const m = /^(`{3,}|~{3,})[ \t]*$/.exec(inner)
      if (m && m[1][0] === fence[0] && m[1].length >= fence.length) fence = null
      continue
    }
    const skip = change(lines, i, out)
    if (skip === 0) out.push(line)
    else i += skip - 1
    const open = /^(`{3,}|~{3,})/.exec(out[out.length - 1].replace(/^(?:[ \t]*>)*[ \t]*/, ""))
    if (open) fence = open[1]
  }
  return out.join("\n")
}

/** A file's text as the view reads it. */
export function moveMathMarkers(md: string): string {
  return outsideFences(md, (lines, i, out) => {
    const block = MATH_OPEN.exec(lines[i])
    if (block) { out.push(block[1] + "$$", block[1] + "typst"); return 1 }
    const fence = MATH_FENCE.exec(lines[i])
    if (fence) { out.push(fence[1] + "math-typst"); return 1 }
    return 0
  })
}

/** The view's text as the file holds it. */
export function restoreMathMarkers(md: string): string {
  return outsideFences(md, (lines, i, out) => {
    const block = BLOCK_OPEN.exec(lines[i])
    if (block && BODY_MARK.test(lines[i + 1] ?? "")) { out.push(block[1] + "$$typst"); return 2 }
    const fence = MOVED_FENCE.exec(lines[i])
    if (fence) { out.push(fence[1] + "math typst"); return 1 }
    return 0
  })
}
