extension-name = Flow-Editor
extension-description = Bausteine per Drag-and-drop, verbunden über typisierte Ports (*.flow.json). Bausteinbibliotheken kommen von anderen Erweiterungen.
flow-generated = { $file } erzeugt – ausführen: { $run }
flow-unsaved = Ungespeicherte Änderungen
flow-counts = { $blocks } Bausteine · { $wires } Verbindungen
flow-issues =
     · { $n ->
        [one] { $n } Problem
       *[other] { $n } Probleme
    }
flow-generate-title = Die { $language }-Datei neben diesen Flow schreiben
flow-generate = { $language } erzeugen
flow-layout = Anordnen
flow-fit = Einpassen
flow-save = Speichern
flow-no-libraries = Keine Bausteinbibliothek ist eingeschaltet. Schalte eine unter Einstellungen → Erweiterungen ein (z. B. Lux.jl).
flow-broken = Diese Datei ist kein gültiger Flow ({ $error }). Es wird nichts hineingeschrieben; korrigiere sie in einem Texteditor und drücke dann Neu laden.
flow-reload = Neu laden
flow-reload-title = Änderungen verwerfen und aus der Datei neu laden
flow-subsystem = Teilsystem
flow-subsystem-title = Ein Teilsystem hinzufügen — ein leerer Untergraph, den man mit einem Doppelklick öffnet und füllt
flow-rotate = ⟳
flow-rotate-title = Den Block um eine Vierteldrehung im Uhrzeigersinn drehen (R)
flow-mirror = ⇋
flow-mirror-title = Den Block links–rechts spiegeln (M)
flow-layout-title = Die Blöcke entlang ihrer Verbindungen von links nach rechts anordnen
flow-fit-title = Den ganzen Flow in die Ansicht einpassen

flow-grid = Raster
flow-grid-title = Rasterweite (0 deaktiviert); Alt für freies Ziehen
flow-plate = Platte
flow-plate-title = Die Platte, in der dieser Block liegt: einmal gezeichnet, für jeden Indexwert wiederholt
flow-plate-none = —
flow-plate-new = neue Platte
flow-plate-index = Index
flow-plate-index-title = Der Indexname der Platte (i, t, layer)
flow-plate-size = Größe
flow-plate-size-title = Wie viele Kopien; leer heißt: so viele wie die Daten
flow-run = Lauf
flow-run-title = Das laufende Modell, dessen Werte die Blöcke zeigen
flow-run-none = kein Lauf
flow-run-running = läuft
flow-run-done = fertig
flow-run-failed = fehlgeschlagen: { $error }
flow-run-lost = ohne Ende abgebrochen
flow-run-step = Schritt { $step } von { $last }
flow-run-step-title = Zu den letzten Schritten zurückgehen
flow-run-follow = Folgen
flow-run-follow-title = Wieder den neuesten Schritt zeigen
flow-run-against = vergleichen mit
flow-run-against-none = nichts
flow-run-vs = gegen { $value }
flow-run-kind = Art
flow-run-model = Modell
flow-run-seed = Startwert
