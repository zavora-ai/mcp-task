# Changelog

## [1.1.0] - 2026-08-13

### Changed
- Upgraded to rmcp 3.1.2 and raised the minimum supported Rust version to 1.94.1.
- Added MCP 2026-07-28 stateless request handling while retaining MCP 2025-11-25 initialization compatibility.

### Added
- Per-request identity and protocol metadata, on-demand discovery/cache hints, and the configured Tasks and sealed MRTR approval policies.

## [1.0.0] - 2026-06-10

Initial release — a broad task & work-management platform.

### Added
- **Lists & tasks** — task lists; tasks with status workflow, priority, due dates, assignee, tags
  (`create_list`, `get_list`, `list_lists`, `list_summary`, `create_task`, `get_task`, `list_tasks`, `update_task`, `assign_task`)
- **Workflow & dependencies** — `set_status` with blocker gating; `add_dependency` with cycle prevention + auto-block; completing a task unblocks dependents and spawns recurrence (daily/weekly/monthly)
  (`set_status`, `add_dependency`)
- **Checklists & comments** — per-task checklists and a comment thread
  (`add_checklist_item`, `set_checklist_item`, `add_comment`, `list_comments`)
- **Analytics** — overdue tasks, workload by assignee, list completion %
  (`overdue`, `workload`, `list_summary`, `audit_log`)
- **Governance** — `delete_task` (destructive, refused if dependents exist) and `bulk_reassign` (broad blast radius) are approval-gated.
- 20 tools total; full audit trail.
- 15 tests (11 integration + 4 manifest); verified end-to-end over MCP stdio.
