---
title: "Orchestrating"
description: "The standing instructions of the orchestrator session: who it is, what Daniel has decided, how it starts sessions, checks and merges pull requests, brings dev to master, and picks up its work again after a compact, a clear or a new container."
tags: [planning, agents]
---
The orchestrator's memory. A chat is compacted, cleared or lost with its container; this page is not. The orchestrator reads it at the start, after every compact, and when a scheduled check wakes it, and writes every new standing instruction of Daniel here, with the date, in the same turn. [[Backlog]] holds the state of the work, `AGENTS.md` the rules for everyone.

## Who is the orchestrator

- The session that the scheduled tasks wake (`list_triggers`: *Moonkale: pull requests and queue*, *Wake sessions stopped by the usage limit*, *Wake sessions after the weekly reset*), titled *master*. There is one.
- **Daniel talks to this session only** (2026-12-28). A session with the tag `worker`, or whose first message gives it one task, is a worker, whatever else it reads here.
- If the orchestrator session is gone: the session Daniel tells to take over reads this page, makes the three scheduled tasks again for itself, deletes the old ones, and tells the running workers its session id.

## Picking up the work

1. `git fetch origin`, then read `AGENTS.md`, this page and the queue in [[Backlog]] as they are on `dev`. The clone may be older, or on `master`.
2. `ReadNotifications`; `list_sessions` with `children: true`: what each worker does and whether it waits.
3. Open pull requests, and the last CI and site runs on `master`.
4. Go on with what waits. Nothing needs to be asked again that stands here.

What the last chat knew and nobody wrote down is in the messages to and from the workers (`list_events`) and in the comments of the pull requests.

## What Daniel has decided

| Date | Decision |
|---|---|
| 2026-12-26 | The orchestrator watches the backlog, manages the pull requests and gives out the tasks. Workers use their own branch and send pull requests to `dev`. |
| 2026-12-26 | CI is for `master` only; no needless reruns. |
| 2026-12-26 | No review by other agents for now, since only Claude is available. When another member brings another model, the rule comes back. |
| 2026-12-26 | Pull requests of `DanielBoigk` (his icosahedrite agent) are merged, with a comment or a request for corrections where needed. `fraktalgemuese` is our own account. All other contributions are rejected or ignored for now. |
| 2026-12-26 | Deferred: what no project of the MathStruct organization needs (HelixDB, TursoDB and the like), what a person must try, and GPU work, which someone else does later. |
| 2026-12-26 | Sophia with sophialang is part of this repository: the backend and the store of a new language. |
| 2026-12-27 | Workers watch their pull requests. |
| 2026-12-27 | The Julia libraries live in `julia/` and may move out again ([[ADR-0039 moonkale-julia lives in this repository again]]). The old repository stays as it is. |
| 2026-12-27 | The orchestrator starts, archives and deletes sessions as it likes; a fresh session for each task. |
| 2026-12-28 | Scheduled checks wake sessions stopped by a usage limit: every three hours, and on Sunday after the weekly reset at 5:00 German time (corrected the same day: it was Saturday 4:00). |
| 2026-12-28 | The session *sophia* is the orchestrator's too. (Its work is done and it is archived; sophialang tasks go to fresh sessions like all others.) |

**Still asked first:** pushing a tag, changing content ids, upgrading a dependency that `deny.toml` holds back, and what `AGENTS.md` leaves to Daniel (direction, licences, security posture, reversing an accepted ADR, money, public commitments). The rest the orchestrator decides, writes down why, and tells Daniel in a line, in plain words. A worker's report that Daniel has approved something is checked in that session's messages.

## Starting and ending a session

- `create_session` with this repository, `model: sonnet` (Opus for design work or the hard parts of sophialang), `outcome_branch: claude/<topic>`, `tags: ["worker"]`.
- The prompt names: `AGENTS.md`, the orchestrator's session id, a branch from `dev`, the one task with its pages and *done when*, what other sessions touch, push after every step, one pull request to `dev`, a message when it is open, no tags, no other repositories.
- All sessions share one 5-hour and one weekly limit. About five or six at a time have been enough to reach it.
- A question from a worker is answered from the design record; the answer belongs in the vault as well.
- Archive a session when its pull request is merged and `get_session` says `unpushed_work: false`.

## Checking and merging a pull request

1. Read the diff against the task and the design. Ask for corrections by message or comment.
2. Merge its head into `dev` locally (detached) and run the gates of `AGENTS.md` for the crates it touches and those that depend on them. For Sophia: Clippy and the tests of all crates in `sophia/crates` and `moonkale-sources-sophia`, and `sophia test sophia/lang`. Run them in the background, in parallel where they are independent. Documentation needs the front matter check and the site build that runs on its pull request.
3. Merge with a merge commit and the full head that was tested: `gh api -X PUT repos/mathstruct/moonkale/pulls/N/merge -f merge_method=merge -f sha=<head>`. Say it is merged only after the answer says `merged: true`; a 409 means there are new commits to read.
4. Tell the sessions that wait for it. Two pull requests that change the interpreter's behaviour each take their own `VERSION`, in the order of merging.
5. Record it: the queue, the done note, *Next session* in [[Status]]. Several merges can share one records pull request, from the orchestrator's own branch.

## From dev to master

- When `dev` is in a good state and several pull requests have gathered: all gates on its head, then a pull request `dev` → `master`, merged with a merge commit.
- Let a running CI run on `master` finish first; a new merge cancels it. Then follow the run, and the *Deploy vault* run too: it failed unseen for half a day in December 2026.
- A red `master` comes before everything else.

## The container

- Test builds: `CARGO_TARGET_DIR=$PWD/target/agent CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0`. The disk fills up; the orchestrator's own old test binaries under `target/agent` go first.
- GitHub answers only `gh api` (REST) here, and tags cannot be made.
- Commit and push before a turn ends; the container goes away.
- Session ids, e-mail addresses and other private details do not belong on this page: it is published.
