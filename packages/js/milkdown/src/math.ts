// Formulas of the rich view (WP-36). The view tries KaTeX itself and tells Rust
// how that went; Rust picks the renderer (`moonkale-math`) and answers with
// "katex", a Typst SVG, or why neither worked. No renderer choice is made here.

import katex from "katex"
import { Plugin } from "@milkdown/kit/prose/state"

export type MathAnswer =
  | { use: "katex" }
  | { use: "svg"; svg: string }
  | { use: "error"; latex: string | null; typst: string | null }
  | { use: "note"; latex: string | null }

export type OnMath = (id: number, tex: string, display: boolean, katexError: string | null) => void

/** The renderers' bound on one formula's source. */
const MAX_TEX = 16384
/** The most different formulas one view asks about; later ones stay source. */
const MAX_ASKED = 4096
const MARKER = /^typst\s+/

type Entry = { hosts: HTMLElement[]; html: string; answer?: MathAnswer }

export class MathState {
  private entries = new Map<string, Entry>()
  private keys = new Map<number, string>()
  private next = 0

  constructor(
    private macros: Record<string, string>,
    private note: string,
    private onMath?: OnMath,
  ) {}

  /** Draw `tex` into `host`: its source until the answer arrives. */
  render(host: HTMLElement, tex: string, display: boolean): void {
    const key = (display ? "D" : "I") + tex
    host.dataset.mathKey = key
    host.classList.remove("mk-math-error")
    host.removeAttribute("title")
    const known = this.entries.get(key)
    if (known?.answer) return this.paint(host, known, tex)
    host.textContent = tex
    if (known) { known.hosts.push(host); return }
    if (!this.onMath || this.next >= MAX_ASKED) return
    const entry: Entry = { hosts: [host], html: "" }
    this.entries.set(key, entry)
    let katexError: string | null = null
    // A marked formula is Typst's alone: KaTeX is not asked.
    if (!MARKER.test(tex)) {
      try {
        if (tex.length > MAX_TEX) throw new Error("the formula is too large")
        entry.html = katex.renderToString(tex, {
          displayMode: display, throwOnError: true, trust: false, maxExpand: 1000, maxSize: 20,
          strict: "ignore", macros: { ...this.macros },
        })
      } catch (e) {
        katexError = String(e instanceof Error ? e.message : e).slice(0, 500)
      }
    }
    const id = ++this.next
    this.keys.set(id, key)
    this.onMath(id, tex.slice(0, MAX_TEX + 1), display, katexError)
  }

  /** Rust's answer to request `id`. */
  result(id: number, answer: MathAnswer): void {
    const key = this.keys.get(id)
    const entry = key === undefined ? undefined : this.entries.get(key)
    if (key === undefined || !entry) return
    this.keys.delete(id)
    entry.answer = answer
    const tex = key.slice(1)
    // A host that was redrawn with another formula meanwhile keeps that one.
    for (const host of entry.hosts) if (host.dataset.mathKey === key) this.paint(host, entry, tex)
    entry.hosts = []
  }

  private paint(host: HTMLElement, entry: Entry, tex: string): void {
    const answer = entry.answer!
    host.classList.remove("mk-math-error")
    host.removeAttribute("title")
    host.dataset.math = answer.use
    if (answer.use === "katex") host.innerHTML = entry.html
    // Checked in Rust: no script, handler, link or embedded HTML.
    else if (answer.use === "svg") host.innerHTML = answer.svg
    else {
      host.textContent = tex
      const lines: string[] = []
      if (answer.latex) lines.push("LaTeX: " + answer.latex)
      if (answer.use === "error") {
        if (answer.typst) lines.push("Typst: " + answer.typst)
        host.classList.add("mk-math-error")
      } else {
        lines.push(this.note)
        const note = document.createElement("span")
        note.className = "mk-math-note"
        note.textContent = this.note
        host.appendChild(note)
      }
      host.title = lines.join("\n")
    }
  }
}

/** Inline formulas. */
export function inlineMathPlugin(math: MathState): Plugin {
  return new Plugin({
    props: {
      nodeViews: {
        math_inline: (node) => {
          const dom = document.createElement("span")
          dom.dataset.type = "math_inline"
          dom.className = "mk-math"
          let value = String(node.attrs.value)
          dom.dataset.value = value
          math.render(dom, value, false)
          return {
            dom,
            update: (next) => {
              if (next.type !== node.type) return false
              if (String(next.attrs.value) !== value) {
                value = String(next.attrs.value)
                dom.dataset.value = value
                math.render(dom, value, false)
              }
              return true
            },
            ignoreMutation: () => true,
          }
        },
      },
    },
  })
}

/** The code-block languages that are display formulas. */
const BLOCK_LANGUAGES: Record<string, string> = { latex: "", math: "", "math-typst": "typst " }

/**
 * The preview of a formula block. Milkdown sanitizes a preview's HTML, which
 * would drop the glyphs of an SVG, so it gets an empty placeholder that
 * `watchBlocks` fills once it is in the document.
 */
export function blockPreview(language: string, content: string): string | null {
  const prefix = BLOCK_LANGUAGES[language.toLowerCase()]
  if (prefix === undefined || content.trim() === "") return null
  return `<div class="mk-math-block" data-mk-math="${encodeURIComponent(prefix + content)}"></div>`
}

/** Fill the placeholders of `blockPreview` under `root` as they appear. */
export function watchBlocks(root: HTMLElement, math: MathState): () => void {
  const fill = () => {
    for (const host of Array.from(root.querySelectorAll<HTMLElement>(".mk-math-block[data-mk-math]:not([data-math-key])"))) {
      math.render(host, decodeURIComponent(host.dataset.mkMath ?? ""), true)
    }
  }
  const observer = new MutationObserver(fill)
  observer.observe(root, { childList: true, subtree: true })
  return () => observer.disconnect()
}
