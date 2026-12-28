extension-name = Markdown
extension-description = Links panel, Source | Rich markdown tabs, Typst preview.
links-title = Links
typst-preview = Typst preview
md-open-rich = Open markdown files in Rich mode (Source | Rich still switches)
md-font-size = Rich editor font size (px)
md-font = Rich editor font (CSS font-family; empty = the theme's)
md-font-placeholder = e.g. "Source Serif 4", Georgia, serif
md-code-font = Code font in rich notes (CSS font-family)
md-code-font-placeholder = e.g. "JetBrains Mono", monospace
md-source-title = Markdown source (CodeMirror)
md-source = Source
md-rich-title = WYSIWYG (Milkdown) — the markdown is what gets saved
md-rich = Rich
links-no-document = Open a document to see what links to it.
links-no-index = No index for { $name } — open a folder to build one.
links-backlinks = Backlinks
links-backlinks-empty = Nothing links here yet.
links-outgoing = Outgoing
links-outgoing-empty = No links in this document.
links-unresolved = Unresolved link: no file with this name yet
links-missing = { $name } does not exist yet — Create makes the page
links-create-title = Create this page
links-create = Create
unsaved-changes = Unsaved changes
md-rich-meta = rich · click a [[link]] to follow it · type [[ to link a page
save = Save
reload-title = Discard edits and reload from the source
reload = Reload
md-properties = Properties
md-properties-none = none
md-rich-failed = The rich editor did not start: { $error }
retry = Retry
md-katex-ignored = { $file } ignored: { $error }
typst-pages =
    { $n ->
        [one] { $n } page
       *[other] { $n } pages
    }
typst-compiling =  · compiling…
typst-unsafe-svg = This page was not shown: the compiled SVG contained script or embedded HTML.

md-toggle-mode = Markdown: Toggle Source / Rich
md-rich-locked = This note holds math that Rich mode cannot write back. Changes made here are not saved: use Source mode.
md-math-no-typst = Typst formula: no compiler reached, shown as source
md-math-preamble-large = { $file } ignored: larger than 16 KiB
