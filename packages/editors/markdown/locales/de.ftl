extension-name = Markdown
extension-description = Links-Panel, Markdown-Tabs mit Quelle | Rich, Typst-Vorschau.
links-title = Links
typst-preview = Typst-Vorschau
md-open-rich = Markdown-Dateien im Rich-Modus öffnen (Quelle | Rich schaltet weiterhin um)
md-font-size = Schriftgröße im Rich-Editor (px)
md-font = Schrift im Rich-Editor (CSS font-family; leer = die des Designs)
md-font-placeholder = z. B. "Source Serif 4", Georgia, serif
md-code-font = Code-Schrift in Rich-Notizen (CSS font-family)
md-code-font-placeholder = z. B. "JetBrains Mono", monospace
md-source-title = Markdown-Quelltext (CodeMirror)
md-source = Quelle
md-rich-title = WYSIWYG (Milkdown) – gespeichert wird das Markdown
md-rich = Rich
links-no-document = Öffne ein Dokument, um zu sehen, was darauf verlinkt.
links-no-index = Kein Index für { $name } – öffne einen Ordner, um einen aufzubauen.
links-backlinks = Rückverweise
links-backlinks-empty = Noch verlinkt nichts hierher.
links-outgoing = Ausgehend
links-outgoing-empty = Keine Links in diesem Dokument.
links-unresolved = Unaufgelöster Link: noch keine Datei mit diesem Namen
links-missing = { $name } gibt es noch nicht – „Anlegen“ erstellt die Seite
links-create-title = Diese Seite anlegen
links-create = Anlegen
unsaved-changes = Ungespeicherte Änderungen
md-rich-meta = Rich · [[Link]] anklicken zum Folgen · [[ tippen, um eine Seite zu verlinken
save = Speichern
reload-title = Änderungen verwerfen und aus der Quelle neu laden
reload = Neu laden
md-properties = Eigenschaften
md-properties-none = keine
md-rich-failed = Der Rich-Editor ist nicht gestartet: { $error }
retry = Erneut versuchen
md-katex-ignored = { $file } ignoriert: { $error }
typst-pages =
    { $n ->
        [one] { $n } Seite
       *[other] { $n } Seiten
    }
typst-compiling =  · wird kompiliert …
typst-unsafe-svg = Diese Seite wurde nicht angezeigt: das erzeugte SVG enthielt Skript oder eingebettetes HTML.

md-toggle-mode = Markdown: Quelltext / Rich umschalten
md-rich-locked = Diese Notiz enthält Formeln, die der Rich-Modus nicht zurückschreiben kann. Änderungen hier werden nicht gespeichert: bitte den Quelltext-Modus verwenden.
md-math-no-typst = Typst-Formel: kein Compiler erreichbar, Quelltext wird angezeigt
md-math-preamble-large = { $file } ignoriert: größer als 16 KiB
md-settings-ignored = { $file } ignoriert: { $error }
md-math-order = Zuerst versuchter Formel-Renderer
md-math-force = Formeln zeichnen mit
md-math-force-auto = Je Formel passend
md-math-latex = LaTeX (KaTeX)
md-math-typst = Typst
md-normalise-math = Formelbegrenzer auf $ und $$ vereinheitlichen
md-normalise-math-backslashes = Formelbegrenzer auf \( \) und \[ \] vereinheitlichen
md-math-normal = Die Formeln verwenden diese Begrenzer bereits
md-math-normalised = Umgeschriebene Formeln: { $count }; unverändert: { $kept }
md-math-kept = Keine Formel umgeschrieben; zur Wahrung der Bedeutung unverändert: { $kept }
md-math-too-large = Das Dokument ist zum Vereinheitlichen zu groß
md-math-too-much = Zu viele Formeln, um sie auf einmal zu prüfen; nichts wurde geändert
md-math-read-only = Dieses Dokument kann nicht geändert werden
md-math-changed = Das Dokument wurde geändert: Befehl erneut ausführen
