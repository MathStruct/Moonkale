// Formulas of the rich view (WP-36). The view tries KaTeX itself and tells Rust
// how that went; Rust picks the renderer (`moonkale-math`) and answers with
// "katex", a Typst SVG, or why neither worked. No renderer choice is made here.

import katex from "katex"
import { Plugin, TextSelection, type EditorState } from "@milkdown/kit/prose/state"
import { Decoration, DecorationSet } from "@milkdown/kit/prose/view"

export type MathAnswer =
  | { use: "katex" }
  | { use: "svg"; svg: string }
  | { use: "error"; latex: string | null; typst: string | null }
  | { use: "note"; latex: string | null }
  | ({ use: "formula" } & Formula)
  | { use: "source" }

/** A wrapped formula as the shared parser reads it. */
type Formula = { tex: string; display: boolean; marker: "typst" | "latex" | null }

export type OnMath = (id: number, tex: string, display: boolean, marker: string | null, katexError: string | null) => void
export type OnUnwrap = (id: number, code: string) => void

/** First character of a formula `moonkale_math::protect` put into code. */
export const MARK = "\u2063"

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
  private unwrapped = new Map<string, Formula | null>()
  private unwrapping = new Map<number, { code: string; hosts: { host: HTMLElement; block: boolean }[] }>()

  constructor(
    private macros: Record<string, string>,
    private note: string,
    private onMath?: OnMath,
    private onUnwrap?: OnUnwrap,
  ) {}

  /**
   * Draw a formula that stands in code (`code`: the code's text) into `host`.
   * Rust reads it first; a `block` is set as a display formula.
   */
  renderWrapped(host: HTMLElement, code: string, block: boolean): void {
    const key = (block ? "B" : "S") + code
    host.dataset.mathKey = key
    const known = this.unwrapped.get(code)
    if (known) return this.render(host, known.tex, block, known.marker)
    host.textContent = code.replace(MARK, "")
    if (known === null || !this.onUnwrap) return
    for (const waiting of this.unwrapping.values()) {
      if (waiting.code === code) { waiting.hosts.push({ host, block }); return }
    }
    if (this.next >= MAX_ASKED) return
    const id = ++this.next
    this.unwrapping.set(id, { code, hosts: [{ host, block }] })
    this.onUnwrap(id, code.slice(0, MAX_TEX + 64))
  }

  /** Draw `tex` into `host`: its source until the answer arrives. */
  render(host: HTMLElement, tex: string, display: boolean, marker: string | null = null): void {
    const key = (display ? "D" : "I") + (marker ?? "") + "\u0000" + tex
    host.dataset.value = tex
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
    if (marker !== "typst" && !MARKER.test(tex)) {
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
    this.onMath(id, tex.slice(0, MAX_TEX + 1), display, marker, katexError)
  }

  /** Rust's answer to request `id`. */
  result(id: number, answer: MathAnswer): void {
    const wrapped = this.unwrapping.get(id)
    if (wrapped) {
      this.unwrapping.delete(id)
      const formula = answer.use === "formula" ? answer : null
      this.unwrapped.set(wrapped.code, formula)
      for (const { host, block } of wrapped.hosts) {
        if (formula && host.dataset.mathKey === (block ? "B" : "S") + wrapped.code) this.render(host, formula.tex, block, formula.marker)
      }
      return
    }
    const key = this.keys.get(id)
    const entry = key === undefined ? undefined : this.entries.get(key)
    if (key === undefined || !entry) return
    this.keys.delete(id)
    entry.answer = answer
    const tex = key.slice(key.indexOf("\u0000") + 1)
    // A host that was redrawn with another formula meanwhile keeps that one.
    for (const host of entry.hosts) if (host.dataset.mathKey === key) this.paint(host, entry, tex)
    entry.hosts = []
  }

  private paint(host: HTMLElement, entry: Entry, tex: string): void {
    const answer = entry.answer!
    // Answers to `onUnwrap` never reach here.
    if (answer.use === "formula" || answer.use === "source") return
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

/** Formulas in code spans: drawn in their place until the caret is in them. */
export function wrappedMathPlugin(math: MathState): Plugin<DecorationSet> {
  const decorate = (state: EditorState): DecorationSet => {
    const decorations: Decoration[] = []
    state.doc.descendants((node, pos) => {
      if (!node.isText || !node.text?.startsWith(MARK)) return
      if (!node.marks.some((m) => m.type.name === "inlineCode")) return
      const code = node.text
      const to = pos + node.nodeSize
      if (state.selection.from > pos && state.selection.to < to) return
      decorations.push(Decoration.inline(pos, to, { class: "mk-math-hidden" }))
      decorations.push(Decoration.widget(pos, (view, getPos) => {
        const dom = document.createElement("span")
        dom.className = "mk-math mk-math-wrapped"
        dom.contentEditable = "false"
        // A click puts the caret into the source.
        dom.addEventListener("mousedown", (e) => {
          const at = getPos()
          if (at === undefined) return
          e.preventDefault()
          view.dispatch(view.state.tr.setSelection(TextSelection.create(view.state.doc, at + 2)))
          view.focus()
        })
        math.renderWrapped(dom, code, false)
        return dom
      }, { side: -1, key: "mk-math:" + code, ignoreSelection: true }))
    })
    return DecorationSet.create(state.doc, decorations)
  }
  const plugin: Plugin<DecorationSet> = new Plugin<DecorationSet>({
    state: {
      init: (_, state) => decorate(state),
      apply: (tr, old, _previous, state) => (tr.docChanged || tr.selectionSet ? decorate(state) : old),
    },
    props: { decorations: (state) => plugin.getState(state) },
  })
  return plugin
}

/** The code-block languages that are display formulas. */
const BLOCK_LANGUAGES = ["latex", "math", "math-raw"]

/**
 * The preview of a formula block. Milkdown sanitizes a preview's HTML, which
 * would drop the glyphs of an SVG, so it gets an empty placeholder that
 * `watchBlocks` fills once it is in the document.
 */
export function blockPreview(language: string, content: string): string | null {
  const kind = language.toLowerCase()
  if (!BLOCK_LANGUAGES.includes(kind) || content.trim() === "") return null
  return `<div class="mk-math-block" data-mk-kind="${kind}" data-mk-math="${encodeURIComponent(content)}"></div>`
}

/** Fill the placeholders of `blockPreview` under `root` as they appear. */
export function watchBlocks(root: HTMLElement, math: MathState): () => void {
  const fill = () => {
    for (const host of Array.from(root.querySelectorAll<HTMLElement>(".mk-math-block[data-mk-math]:not([data-math-key])"))) {
      const content = decodeURIComponent(host.dataset.mkMath ?? "")
      if (host.dataset.mkKind === "math-raw") math.renderWrapped(host, content, true)
      else math.render(host, content, true)
    }
  }
  const observer = new MutationObserver(fill)
  observer.observe(root, { childList: true, subtree: true })
  return () => observer.disconnect()
}
