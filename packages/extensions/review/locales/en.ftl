extension-name = Review
extension-description = Flashcards and exercises of the MathStruct sites, asked when they are due. Gets them from mathstruct.org.
review-title = Review
review-card = Card
review-show = View: Show Review
review-today-command = Review: Ask today’s cards
review-today = Today
review-start = Start
review-nothing = Nothing more to ask today.
review-next = The next card comes { $when }.
review-due = { $n } due
review-open-due = { $n } still open
review-new = { $n } new
review-put-off = { $n ->
    [one] One card put off
   *[other] { $n } cards put off
}
review-put-off-about = That was everything else for today. What you leave comes back tomorrow.
review-put-off-ask = Ask them now
review-open = Still open
review-collections = Collections
review-welcome = Choose what you want to learn. Your answers stay on this device.
review-choose = Choose collections…
review-choose-done = Done
review-search = Search collections
review-loading = Loading…
review-add = Add { $title }
review-remove = Remove { $title } (your answers stay)
review-builds-on = It builds on { $names }.
review-add-too = Add them too
review-new-per-day = New cards a day
review-history = Your answers
review-history-about = { $n ->
    [one] One entry on this device. The file is the learning app’s, so you can go on there and here.
   *[other] { $n } entries on this device. The file is the learning app’s, so you can go on there and here.
}
review-export = Export
review-import = Import…
review-imported = { $added } added, { $known } already here.{ $differing ->
    [0] { "" }
   *[other] { " " }{ $differing } differ from yours; yours stay.
}{ $bad ->
    [0] { "" }
   *[other] { " " }{ $bad } lines could not be read.
}
review-import-failed = The file could not be read: { $error }
review-unreadable = { $n } entries were made by a newer version and are left out.
review-not-stored = Your answer could not be stored: { $error }
review-download-failed = It could not be downloaded: { $error }
review-no-network = Review may not use the network. Allow it in the Extensions panel.
review-in-0 = today
review-in = { $n ->
    [one] tomorrow
   *[other] in { $n } days
}
review-left = { $n } left
review-is-new = New
review-is-open = Still open
review-is-changed = Its text has changed since your last answer
review-needs = It builds on
review-hint = Hint
review-show-answer = Show answer
review-show-solution = Show solution
review-show-proof = Show proof
review-hide = Don’t know, keep it hidden
review-later = Not now
review-how-well = How well did you know it?
review-grade-again = Again
review-grade-hard = Hard
review-grade-good = Good
review-grade-easy = Easy
review-said-not-now = Put off to the end.
review-said-hidden = Kept hidden. It comes back { $when }.
review-undo = Undo
