# Parallel work in Moonkale

The orchestrator records the base SHA, assigns disjoint paths and reserves one worktree, target directory, browser port and display per active writer. Inspect `git worktree list` and check running processes before reuse. Consult the slot script and machine limits in the final sections of `markdown/problems/Running Several Agents.md`. Treat old names, prompts and branch assignments there as history.

Reserve ADR and problem numbers before concurrent work. Assign one owner for shared manifests, translations and status. Include untracked files and exact test commands in handovers. Inspect the combined diff, resolve integration issues and rerun affected checks. Release only resources started by this task.

## Decisions while agents run (Daniel, 2026-10-14)

The coordinator **decides** everything that isn't fundamental to the project, records the decision and its reason in the relevant page, and tells Daniel in a line:
- naming, defaults, placements, the order of packages;
- proposed ADRs that refine an accepted direction;
- how a requirement is read.

Only **fundamental** decisions go to Daniel, batched into one short list:
- the project's direction and scope;
- licensing;
- security posture;
- reversing an accepted ADR;
- anything that costs money or makes a public commitment.

Workers ask the coordinator, never Daniel, through their HANDOFF files.
