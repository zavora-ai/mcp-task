# Task MCP Server

[![Crates.io](https://img.shields.io/crates/v/mcp-task.svg)](https://crates.io/crates/mcp-task)
[![License](https://img.shields.io/badge/license-Apache--2.0-blue.svg)](LICENSE)
[![ADK-Rust Enterprise](https://img.shields.io/badge/ADK--Rust-Enterprise-purple.svg)](https://enterprise.adk-rust.com)
[![Registry Ready](https://img.shields.io/badge/ADK_Registry-Ready-green.svg)](https://www.zavora.ai)

A task & work-management platform for [ADK-Rust Enterprise](https://enterprise.adk-rust.com) operations agents. 20 MCP tools covering task lists, tasks with a **status workflow**, priority and due dates, assignment, **dependencies (with cycle + blocker detection)**, **recurring tasks**, checklists, comments, and workload/overdue analytics — over an audit trail.

## A platform, not a point solution

This is modeled as a general task/work-management backbone (à la Asana / Todoist / Jira tasks), so operations agents are clients of one shared system:

| Agent | Domain | Uses |
|-------|--------|------|
| **Store Operations Assistant** | retail-ecommerce | `list_tasks`, `set_status`, `add_dependency`, `overdue`, `list_summary`, `assign_task` |

It shines for **checklists with order** (opening/closing routines), **recurring tasks** (daily counts, monthly maintenance), and keeping an eye on **what's overdue and who's overloaded**.

## Architecture

<p align="center">
  <img src="https://raw.githubusercontent.com/zavora-ai/mcp-task/main/docs/architecture.svg" alt="Task MCP Architecture" width="780"/>
</p>

## Capabilities

- **Lists & tasks** — task lists by category; tasks with priority, assignee, due date, tags, and a status workflow (todo → blocked → in_progress → done / cancelled).
- **Dependencies** — `add_dependency` builds a DAG with **cycle prevention**; a task with unfinished dependencies is **Blocked** and can't be started/completed. Completing a task **unblocks** its dependents.
- **Recurrence** — completing a daily/weekly/monthly task **spawns the next occurrence** (due date advanced, checklist reset).
- **Checklists & comments** — sub-item checklists per task and a comment thread.
- **Analytics** — `overdue` (past-due open tasks, most overdue first), `workload` (open tasks per assignee), and `list_summary` (status mix + completion %).

## Governance posture

- **Two writes are gated** (`requires_approval`): `delete_task` (destructive — removes a task and its comments; refused if other tasks depend on it) and `bulk_reassign` (mass reassignment with broad blast radius). Day-to-day status/assignment/edits are normal internal writes.
- **Workflow integrity** — blocker gating prevents starting blocked work; dependency cycles are rejected; delete is refused while dependents exist. Everything is on the audit trail (`audit_log`).
- **Reads are `read_only`**. Sample data is fictitious.

## Tools (20)

### Lists (4)
`create_list` · `get_list` · `list_lists` · `list_summary`

### Tasks & Workflow (7)
`create_task` · `get_task` · `list_tasks` · `update_task` · `assign_task` · `set_status` · `add_dependency`

### Checklists & Comments (4)
`add_checklist_item` · `set_checklist_item` · `add_comment` · `list_comments`

### Destructive, Bulk & Analytics (5)
`delete_task` (gated) · `bulk_reassign` (gated) · `overdue` · `workload` · `audit_log`

## Example

```jsonc
// Store opening routine: dependency + completion unblocks the next step
{"name": "add_dependency", "arguments": {"task_id": "TSK-1003", "depends_on": "TSK-1002"}}
{"name": "set_status", "arguments": {"task_id": "TSK-1002", "status": "done"}}   // unblocks + spawns tomorrow's recurrence

// Operations oversight
{"name": "overdue", "arguments": {}}
{"name": "workload", "arguments": {}}
{"name": "list_summary", "arguments": {"list_id": "LST-1000"}}
```

## Install & run

```bash
cargo install mcp-task
mcp-task            # serves MCP over stdio
```

Or build from source:

```bash
git clone https://github.com/zavora-ai/mcp-task
cd mcp-task && cargo build --release
./target/release/mcp-task
```

## Registry manifest

```toml
server_id = "mcp_task"
display_name = "Task / Work Management"
version = "1.0.0"
domain = "retail-ecommerce"
risk_level = "medium"
writes_allowed = "gated"
```

The full [`mcp-server.toml`](mcp-server.toml) declares all 20 tools with risk classes and approval gates for registry onboarding.

## License

Apache-2.0

## rmcp and MCP compatibility

This server is built with [`rmcp` 3.1.2](https://github.com/modelcontextprotocol/rust-sdk/releases/tag/rmcp-v3.1.2) and requires Rust 1.94.1 or newer. The rmcp 3 rollout retains legacy MCP initialization compatibility and targets MCP protocol revisions `2025-11-25` and `2026-07-28`.

## MCP 2026-07-28 rollout (P4 workflow/business)

This server uses `rmcp` 3.1.2 and `adk-mcp-sdk` 0.2 with a minimum supported
Rust version of **1.94.1**. It accepts stateless MCP 2026 requests with
per-request protocol, client identity, and capability metadata while retaining
the legacy MCP 2025-11-25 initialize flow for ordinary tools.

- **Tasks:** `create_task`, `update_task`, `assign_task`, `delete_task`, `bulk_reassign`
- **MRTR approvals:** `delete_task`, `bulk_reassign`
- **Discovery and routing:** rmcp serves on-demand discovery and validates the
  per-request protocol envelope; HTTP deployments can route with `Mcp-Method`
  and `Mcp-Name`. The packaged binary currently uses stdio.
- **Caching:** `tools/list` returns a public `ttlMs` of 60,000 for MCP 2026;
  rmcp omits the cache fields for legacy clients.
- **Deprecated extensions:** this server does not add new Roots, Sampling, or
  dynamic client-registration dependencies.

Protected tools require `MCP_REQUEST_STATE_KEY` with at least 32 high-entropy
bytes. All replicas must share that key so sealed approval state can resume on
another instance. Approval state is bound to the client identity, tool, and
arguments and expires after two minutes. Missing identity, invalid state,
rejection, or legacy protocol use fails closed. Task records are process-local
for the current stdio runtime; use a durable task store before deploying the
server behind scale-to-zero HTTP infrastructure.
