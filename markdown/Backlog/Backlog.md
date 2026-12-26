---
title: "Backlog"
description: Where the open tasks are, how a task is picked and closed, and where finished tasks go. One task per agent session; the handoff to the next session is the top section of Status.
tags: [planning, agents, moc]
---
**Open tasks** are the packages in [[Work Packages]] (one row each: what, touches, depends on, size, done when), and Sophia's in [[Sophia Backlog]]. The *queue* at the top of [[Work Packages]] says what comes next. A request from Daniel, a problem or an audit that asks for new work gets a row in its lane there, with a number from the reservation table.

**Finished tasks** move from Work Packages to this folder's `Backlog Done <yyyy-mm>.md` (one note per month, newest at the top), with the date, the commit and one line on what was verified and how.

**One task per session.** When a task is finished:

1. its gates pass and its pull request to `dev` is open, as `AGENTS.md` describes. The pull request moves the row to the month's done note;
2. the orchestrator merges it, updates the queue, and overwrites the "Next session" section of [[Status]] when it merges `dev` into `master`. History belongs in the done note, not there.

**Several sessions.** The orchestrator gives out the tasks and merges the pull requests (`AGENTS.md`, *How the sessions work together*).
