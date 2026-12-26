extension-name = Flow editor
extension-description = Drag-and-drop blocks wired by typed ports (*.flow.json). Block libraries come from other extensions.
flow-generated = Generated { $file } — run: { $run }
flow-unsaved = Unsaved changes
flow-counts = { $blocks } blocks · { $wires } wires
flow-issues =
     · { $n ->
        [one] { $n } issue
       *[other] { $n } issues
    }
flow-generate-title = Write the { $language } file next to this flow
flow-generate = Generate { $language }
flow-layout = Layout
flow-fit = Fit
flow-save = Save
flow-no-libraries = No block libraries are enabled. Turn one on in Settings → Extensions (e.g. Lux.jl).
flow-broken = This file is not a valid flow ({ $error }). Nothing is written to it; fix it in a text editor, then press Reload.
flow-reload = Reload
flow-reload-title = Discard edits and reload from the file
flow-subsystem = Subsystem
flow-subsystem-title = Add a subsystem — an empty subflow you enter with a double-click and fill
flow-rotate = ⟳
flow-rotate-title = Turn the block a quarter clockwise (R)
flow-mirror = ⇋
flow-mirror-title = Mirror the block left to right (M)
flow-layout-title = Arrange the blocks left to right, by their wires
flow-fit-title = Fit the whole flow into the view

flow-grid = Grid
flow-grid-title = Grid spacing (0 disables); hold Alt to drag freely
flow-plate = plate
flow-plate-title = The plate this block is in: drawn once, repeated for each index value
flow-plate-none = —
flow-plate-new = new plate
flow-plate-index = index
flow-plate-index-title = The plate's index name (i, t, layer)
flow-plate-size = size
flow-plate-size-title = How many copies; empty means as many as the data
flow-run = Run
flow-run-title = The running model whose values the blocks show
flow-run-none = no run
flow-run-running = running
flow-run-done = done
flow-run-failed = failed: { $error }
flow-run-lost = stopped without an end
flow-run-step = step { $step } of { $last }
flow-run-step-title = Go back over the last steps
flow-run-follow = Follow
flow-run-follow-title = Show the newest step again
flow-run-against = compare with
flow-run-against-none = nothing
flow-run-vs = vs { $value }
flow-run-kind = kind
flow-run-model = model
flow-run-seed = seed
