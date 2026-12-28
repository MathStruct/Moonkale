//! *Normalise math* (WP-36): the active document's formulas in one pair of
//! delimiters, as one undoable edit.

use crate::L;
use dioxus::prelude::*;
use moonkale_ext_api::editor::TextChange;
use moonkale_ext_api::workspace::proposals::ProposalConflict;
use moonkale_ext_api::{t, Workspace};
use moonkale_math::{normalise, Target, MAX_SOURCE};

pub fn run(mut ws: Workspace, target: Target) {
    let Some((node, doc)) = ws.active_document() else {
        return;
    };
    if !crate::extension::is_markdown(&doc.peek().node) {
        return;
    }
    let text = doc.peek().text.clone();
    if text.len() > MAX_SOURCE {
        ws.set_status(t!(ws, L, "md-math-too-large"));
        return;
    }
    let done = normalise(&text, target);
    if done.gave_up {
        ws.set_status(t!(ws, L, "md-math-too-much"));
        return;
    }
    if done.changes.is_empty() {
        ws.set_status(match done.kept {
            0 => t!(ws, L, "md-math-normal"),
            kept => t!(ws, L, "md-math-kept", kept = kept.to_string()),
        });
        return;
    }
    let count = done.changes.len();
    let changes = done
        .changes
        .into_iter()
        .map(|c| TextChange {
            removed_text: text[c.range.clone()].to_string(),
            range: c.range,
            inserted_text: c.text,
        })
        .collect();
    // The Rich view edits the text alone: bring a session it left behind up to
    // date, or the edit is refused as stale.
    if let Some(mut session) = ws.editor_session(node) {
        if session.peek().snapshot().text != text {
            let _ = session.with_mut(|s| s.replace_from_workspace(text.clone()));
        }
    }
    let applied = ws
        .document_edit_base(node)
        .and_then(|base| base.propose(changes))
        .and_then(|proposal| proposal.apply(ws));
    ws.set_status(match applied {
        Ok(_) => t!(
            ws,
            L,
            "md-math-normalised",
            count = count.to_string(),
            kept = done.kept.to_string()
        ),
        Err(ProposalConflict::LimitExceeded) => t!(ws, L, "md-math-too-large"),
        Err(ProposalConflict::UnsupportedSource) => t!(ws, L, "md-math-read-only"),
        Err(_) => t!(ws, L, "md-math-changed"),
    });
}
