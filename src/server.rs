//! MCP tool surface for the task platform.
//!
//! Reads (lists, tasks, comments, overdue, workload, summary) are `read_only`.
//! Most writes are `internal_write`. Two are gated (`requires_approval`):
//! `delete_task` (destructive — removes a task and its comments) and
//! `bulk_reassign` (mass reassignment with broad blast radius).

use crate::store::TaskStore;
use crate::types::*;
use adk_mcp_sdk::{HealthCheck, HealthStatus};
use chrono::NaiveDate;
use rmcp::{handler::server::wrapper::Parameters, schemars, tool, tool_router};
use serde::Deserialize;
use std::sync::Arc;

fn dactor() -> String { "agent".into() }
fn date(s: &Option<String>) -> Option<NaiveDate> { s.as_ref().and_then(|x| NaiveDate::parse_from_str(x, "%Y-%m-%d").ok()) }
fn dlimit() -> usize { 50 }

// ─── inputs ───────────────────────────────────────────────────────────────

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct CreateListInput { pub name: String, #[serde(default = "dgen")] pub category: String, #[serde(default = "dactor")] pub owner: String, #[serde(default = "dactor")] pub actor: String }
fn dgen() -> String { "general".into() }
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ListIdInput { pub list_id: String }
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ListListsInput { pub category: Option<String> }
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct EmptyInput {}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct CreateTaskInput {
    pub list_id: String,
    pub title: String,
    #[serde(default)] pub description: String,
    #[serde(default = "dnormal")] pub priority: Priority,
    pub assignee: Option<String>,
    pub due_date: Option<String>,
    #[serde(default = "dnone")] pub recurrence: Recurrence,
    #[serde(default)] pub tags: Vec<String>,
    #[serde(default = "dactor")] pub actor: String,
}
fn dnormal() -> Priority { Priority::Normal }
fn dnone() -> Recurrence { Recurrence::None }
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct TaskIdInput { pub task_id: String }
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ListTasksInput { pub list_id: Option<String>, pub status: Option<Status>, pub assignee: Option<String> }
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct UpdateTaskInput { pub task_id: String, pub title: Option<String>, pub description: Option<String>, pub priority: Option<Priority>, pub due_date: Option<String>, #[serde(default = "dactor")] pub actor: String }
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct AssignInput { pub task_id: String, pub assignee: String, #[serde(default = "dactor")] pub actor: String }
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SetStatusInput { pub task_id: String, pub status: Status, #[serde(default = "dactor")] pub actor: String }
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct DependencyInput { pub task_id: String, pub depends_on: String, #[serde(default = "dactor")] pub actor: String }

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ChecklistAddInput { pub task_id: String, pub text: String, #[serde(default = "dactor")] pub actor: String }
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ChecklistSetInput { pub task_id: String, pub index: usize, #[serde(default = "dtrue")] pub done: bool, #[serde(default = "dactor")] pub actor: String }
fn dtrue() -> bool { true }
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct CommentInput { pub task_id: String, #[serde(default = "dactor")] pub author: String, pub body: String, #[serde(default = "dactor")] pub actor: String }

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct DeleteInput { pub task_id: String, #[serde(default = "dactor")] pub actor: String }
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct BulkReassignInput { pub from: String, pub to: String, #[serde(default = "dactor")] pub actor: String }
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct OverdueInput { pub list_id: Option<String> }
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct AuditLogInput { #[serde(default = "dlimit")] pub limit: usize }

// ─── server ───────────────────────────────────────────────────────────────

#[derive(Clone)]
pub struct TaskServer { pub store: Arc<TaskStore> }

#[tool_router]
impl TaskServer {
    // lists
    #[tool(description = "Create a task list.")]
    fn create_list(&self, Parameters(i): Parameters<CreateListInput>) -> String {
        let l = self.store.create_list(&i.name, &i.category, &i.owner, &i.actor);
        serde_json::to_string_pretty(&l).unwrap()
    }

    #[tool(description = "Get a task list.")]
    fn get_list(&self, Parameters(i): Parameters<ListIdInput>) -> String {
        match self.store.get_list(&i.list_id) {
            Some(l) => serde_json::to_string_pretty(&l).unwrap(), None => format!("List not found: {}", i.list_id) }
    }

    #[tool(description = "List task lists, optionally by category.")]
    fn list_lists(&self, Parameters(i): Parameters<ListListsInput>) -> String {
        let v = self.store.list_lists(i.category.as_deref());
        serde_json::to_string_pretty(&serde_json::json!({"count": v.len(), "lists": v})).unwrap()
    }

    #[tool(description = "Summary of a list: task counts by status and completion %.")]
    fn list_summary(&self, Parameters(i): Parameters<ListIdInput>) -> String {
        match self.store.list_summary(&i.list_id) {
            Some(v) => serde_json::to_string_pretty(&v).unwrap(), None => format!("List not found: {}", i.list_id) }
    }

    // tasks
    #[tool(description = "Create a task in a list. priority: low/normal/high/urgent; recurrence: none/daily/weekly/monthly.")]
    fn create_task(&self, Parameters(i): Parameters<CreateTaskInput>) -> String {
        match self.store.create_task(&i.list_id, &i.title, &i.description, i.priority, i.assignee, date(&i.due_date), i.recurrence, i.tags, &i.actor) {
            Ok(t) => serde_json::to_string_pretty(&t).unwrap(), Err(e) => format!("Error: {e}") }
    }

    #[tool(description = "Get a task by id.")]
    fn get_task(&self, Parameters(i): Parameters<TaskIdInput>) -> String {
        match self.store.get_task(&i.task_id) {
            Some(t) => serde_json::to_string_pretty(&t).unwrap(), None => format!("Task not found: {}", i.task_id) }
    }

    #[tool(description = "List tasks, optionally by list, status, and/or assignee.")]
    fn list_tasks(&self, Parameters(i): Parameters<ListTasksInput>) -> String {
        let v = self.store.list_tasks(i.list_id.as_deref(), i.status, i.assignee.as_deref());
        serde_json::to_string_pretty(&serde_json::json!({"count": v.len(), "tasks": v})).unwrap()
    }

    #[tool(description = "Update a task's title/description/priority/due date.")]
    fn update_task(&self, Parameters(i): Parameters<UpdateTaskInput>) -> String {
        match self.store.update_task(&i.task_id, i.title, i.description, i.priority, date(&i.due_date), &i.actor) {
            Ok(t) => serde_json::to_string_pretty(&t).unwrap(), Err(e) => format!("Error: {e}") }
    }

    #[tool(description = "Assign a task to someone.")]
    fn assign_task(&self, Parameters(i): Parameters<AssignInput>) -> String {
        match self.store.assign_task(&i.task_id, &i.assignee, &i.actor) {
            Ok(t) => serde_json::to_string_pretty(&t).unwrap(), Err(e) => format!("Error: {e}") }
    }

    #[tool(description = "Set a task's status (todo/blocked/in_progress/done/cancelled). Moving to in_progress/done is refused while dependencies are unfinished; completing a recurring task spawns the next occurrence and unblocks dependents.")]
    fn set_status(&self, Parameters(i): Parameters<SetStatusInput>) -> String {
        match self.store.set_status(&i.task_id, i.status, &i.actor) {
            Ok(t) => serde_json::to_string_pretty(&t).unwrap(), Err(e) => format!("Error: {e}") }
    }

    #[tool(description = "Add a dependency: task_id depends on depends_on (must be Done first). Rejects self-reference and cycles; marks the task Blocked if the dependency is unfinished.")]
    fn add_dependency(&self, Parameters(i): Parameters<DependencyInput>) -> String {
        match self.store.add_dependency(&i.task_id, &i.depends_on, &i.actor) {
            Ok(t) => serde_json::to_string_pretty(&t).unwrap(), Err(e) => format!("Error: {e}") }
    }

    // checklist
    #[tool(description = "Add a checklist item to a task.")]
    fn add_checklist_item(&self, Parameters(i): Parameters<ChecklistAddInput>) -> String {
        match self.store.add_checklist_item(&i.task_id, &i.text, &i.actor) {
            Ok(t) => serde_json::to_string_pretty(&t).unwrap(), Err(e) => format!("Error: {e}") }
    }

    #[tool(description = "Check/uncheck a checklist item by index.")]
    fn set_checklist_item(&self, Parameters(i): Parameters<ChecklistSetInput>) -> String {
        match self.store.set_checklist_item(&i.task_id, i.index, i.done, &i.actor) {
            Ok(t) => serde_json::to_string_pretty(&t).unwrap(), Err(e) => format!("Error: {e}") }
    }

    // comments
    #[tool(description = "Add a comment to a task.")]
    fn add_comment(&self, Parameters(i): Parameters<CommentInput>) -> String {
        match self.store.add_comment(&i.task_id, &i.author, &i.body, &i.actor) {
            Ok(c) => serde_json::to_string_pretty(&c).unwrap(), Err(e) => format!("Error: {e}") }
    }

    #[tool(description = "List a task's comments.")]
    fn list_comments(&self, Parameters(i): Parameters<TaskIdInput>) -> String {
        let v = self.store.comments_for(&i.task_id);
        serde_json::to_string_pretty(&serde_json::json!({"count": v.len(), "comments": v})).unwrap()
    }

    // destructive / bulk (gated)
    #[tool(description = "Delete a task (and its comments). Refused if other tasks depend on it. Destructive — gated.")]
    fn delete_task(&self, Parameters(i): Parameters<DeleteInput>) -> String {
        match self.store.delete_task(&i.task_id, &i.actor) {
            Ok(()) => serde_json::to_string_pretty(&serde_json::json!({"deleted": i.task_id})).unwrap(), Err(e) => format!("Error: {e}") }
    }

    #[tool(description = "Bulk-reassign all of one person's open tasks to another. Broad blast radius — gated.")]
    fn bulk_reassign(&self, Parameters(i): Parameters<BulkReassignInput>) -> String {
        match self.store.bulk_reassign(&i.from, &i.to, &i.actor) {
            Ok(n) => serde_json::to_string_pretty(&serde_json::json!({"from": i.from, "to": i.to, "reassigned": n})).unwrap(), Err(e) => format!("Error: {e}") }
    }

    // analytics
    #[tool(description = "Overdue tasks (past due, not done/cancelled), most overdue first.")]
    fn overdue(&self, Parameters(i): Parameters<OverdueInput>) -> String {
        serde_json::to_string_pretty(&self.store.overdue(i.list_id.as_deref())).unwrap()
    }

    #[tool(description = "Workload: open task counts per assignee (and unassigned).")]
    fn workload(&self, Parameters(_): Parameters<EmptyInput>) -> String {
        serde_json::to_string_pretty(&self.store.workload()).unwrap()
    }

    #[tool(description = "Recent audit-trail entries (most recent first).")]
    fn audit_log(&self, Parameters(i): Parameters<AuditLogInput>) -> String {
        let v = self.store.audit_log(i.limit);
        serde_json::to_string_pretty(&serde_json::json!({"count": v.len(), "entries": v})).unwrap()
    }
}

#[async_trait::async_trait]
impl HealthCheck for TaskServer {
    async fn check_health(&self) -> HealthStatus {
        HealthStatus { healthy: true, message: Some("operational".into()), latency_ms: Some(1) }
    }
}

adk_mcp_sdk::mcp_2026_server! {
    server: TaskServer,
    task_tools: ["create_task", "update_task", "assign_task", "delete_task", "bulk_reassign"],
    approval_tools: ["delete_task", "bulk_reassign"],
    cache_ttl_ms: 60_000,
}
