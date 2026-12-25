//! The tables of Moonkale's state and how their keys are laid out — the
//! schema the comparison (phase 5) measures and the migration fills. The
//! record *types* stay with their owners (`ext-api` settings, `core` events,
//! the agent's sessions); each implements [`crate::Record`] for its table
//! when it moves here.
//!
//! | table | key | value | today in |
//! |---|---|---|---|
//! | [`SETTINGS`] | `str(scope)` — `"user"`, `"folder"` + `str(folder id)`, later `"project"` + `str(id)` | the settings file of that scope | the user scope here since phase 5.18 on desktop and phone (`settings.json` imported once); the web keeps `localStorage["moonkale.settings"]`; the folder scope stays in `.moonkale/settings.json` (it travels with the folder) |
//! | [`SESSIONS`] | `str(session id)` | named workspace metadata and settings | client state store |
//! | [`SESSION_SOURCES`] | `str(session id)` | member source descriptors | client state store |
//! | [`SESSION_STATE`] | `str("active")` | last selected session id | client state store |
//! | [`LAYOUT`] | `str(session id) · str(folder id)` | layout, open and active documents | client state store |
//! | [`AGENT_SESSIONS`] | `str(folder id) · str("local") · str(session id)`: legacy local key (migrated to `folder · local · $session · outer id · conversation id`); `str(folder id) · str("server") · str(session id)`: a server conversation head (title, started, owning outer_session), `· u64(n)` its `n`th transcript item | agent sessions, in the store of the folder's host | here since phase 5.15 (was `.moonkale/agent-sessions/`, imported once) |
//! | [`EVENTS`] | `str(folder id) · u128(event id)` | one entity-log event, compaction snapshots included (they are events) — in the store of the machine that hosts the folder | here since phase 5.10 (was `.moonkale/history.jsonl`, imported once) |
//! | [`SNAPSHOTS`] | — | reserved: snapshots turned out to be events ([`EVENTS`]) | — |
//! | [`RECOVERY`] | `str(session id) · str(source) · str(document) · str(base version)` | bounded unsaved buffer and base text | client-local store since WP-56 |
//! | [`PROJECTS`] | `str(project id)` | a project ([[Projects and Sources]]) | — (not built) |
//! | [`LEARNING`] | `str("event") · str(event id)`: one answer or undo; `str("setup")`; `str("site") · str(site)` and `str("page") · str(site/page)`: what a site published, kept to work offline (desktop and phone) | flashcards and exercises (`ext-review`, ADR-0033) | client-local store since WP-81 |
//! | [`RUNS`] | `str(session id) · u128(run id)` | the head of a run ([`crate::runs`], ADR-0034) | the store of the folder's host, written by `ext-runs` since WP-38 (ADR-0037) |
//! | [`RUN_STEPS`] | … `· u64(n)` | a workflow's step; step 0 of a model is its log | as above |
//! | [`RUN_SERIES`] | … `· str(name)` | a measured series, at most 1024 buckets | as above |
//! | [`INDEX`] | `str(source id) · str(content hash) · str(model)` | derived data (symbols, chunks, embeddings) | memory only |
//!
//! Secrets are never stored here.

pub const SESSIONS: &str = "sessions";
pub const SESSION_SOURCES: &str = "session_sources";
pub const SESSION_STATE: &str = "session_state";

pub const SETTINGS: &str = "settings";
pub const LAYOUT: &str = "layout";
pub const AGENT_SESSIONS: &str = "agent_sessions";
pub const EVENTS: &str = "events";
pub const SNAPSHOTS: &str = "snapshots";
pub const RECOVERY: &str = "recovery";
pub const PROJECTS: &str = "projects";
pub const LEARNING: &str = "learning";
pub const RUNS: &str = "runs";
pub const RUN_STEPS: &str = "run_steps";
pub const RUN_SERIES: &str = "run_series";
pub const INDEX: &str = "index";

/// Every table, for tools that list or export the store.
pub const ALL: &[&str] = &[
    SESSIONS,
    SESSION_SOURCES,
    SESSION_STATE,
    SETTINGS,
    LAYOUT,
    AGENT_SESSIONS,
    EVENTS,
    SNAPSHOTS,
    RECOVERY,
    PROJECTS,
    LEARNING,
    RUNS,
    RUN_STEPS,
    RUN_SERIES,
    INDEX,
];
