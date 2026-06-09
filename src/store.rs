//! In-memory task store with seeded data and engines.
//!
//! Thread-safe via per-collection `Mutex`. IDs come from a monotonic sequence
//! (`PREFIX-{n}` from 1000). Every state change appends to an audit trail.
//! Engines: status workflow with blocker gating, dependency cycle detection,
//! recurrence spawning on completion, and overdue/workload analytics.

use crate::types::*;
use chrono::{Duration, NaiveDate, Utc};
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

pub struct TaskStore {
    lists: Mutex<HashMap<String, TaskList>>,
    tasks: Mutex<HashMap<String, Task>>,
    comments: Mutex<Vec<Comment>>,
    audit_log: Mutex<Vec<AuditEntry>>,
    seq: Mutex<u64>,
}

impl Default for TaskStore {
    fn default() -> Self {
        Self::new()
    }
}

impl TaskStore {
    pub fn new() -> Self {
        let s = TaskStore {
            lists: Mutex::new(HashMap::new()),
            tasks: Mutex::new(HashMap::new()),
            comments: Mutex::new(Vec::new()),
            audit_log: Mutex::new(Vec::new()),
            seq: Mutex::new(1000),
        };
        s.seed();
        s
    }

    fn next(&self, prefix: &str) -> String {
        let mut n = self.seq.lock().unwrap();
        *n += 1;
        format!("{prefix}-{n}")
    }

    fn audit(&self, actor: &str, action: &str, detail: impl Into<String>) {
        self.audit_log.lock().unwrap().push(AuditEntry { at: Utc::now(), actor: actor.to_string(), action: action.to_string(), detail: detail.into() });
    }

    pub fn list_exists(&self, id: &str) -> bool { self.lists.lock().unwrap().contains_key(id) }

    // ─── lists ───────────────────────────────────────────────────────────

    pub fn create_list(&self, name: &str, category: &str, owner: &str, actor: &str) -> TaskList {
        let l = TaskList { id: self.next("LST"), name: name.to_string(), category: category.to_string(), owner: owner.to_string(), created_at: Utc::now() };
        self.lists.lock().unwrap().insert(l.id.clone(), l.clone());
        self.audit(actor, "create_list", l.id.clone());
        l
    }

    pub fn get_list(&self, id: &str) -> Option<TaskList> {
        self.lists.lock().unwrap().get(id).cloned()
    }

    pub fn list_lists(&self, category: Option<&str>) -> Vec<TaskList> {
        let mut v: Vec<TaskList> = self.lists.lock().unwrap().values().filter(|l| category.is_none_or(|c| l.category.eq_ignore_ascii_case(c))).cloned().collect();
        v.sort_by(|a, b| a.name.cmp(&b.name));
        v
    }

    // ─── tasks ───────────────────────────────────────────────────────────

    #[allow(clippy::too_many_arguments)]
    pub fn create_task(&self, list_id: &str, title: &str, description: &str, priority: Priority, assignee: Option<String>, due_date: Option<NaiveDate>, recurrence: Recurrence, tags: Vec<String>, actor: &str) -> Result<Task, String> {
        if !self.list_exists(list_id) { return Err(format!("List not found: {list_id}")); }
        let now = Utc::now();
        let t = Task {
            id: self.next("TSK"),
            list_id: list_id.to_string(),
            title: title.to_string(),
            description: description.to_string(),
            status: Status::Todo,
            priority,
            assignee,
            due_date,
            depends_on: Vec::new(),
            recurrence,
            tags: tags.into_iter().map(|s| s.to_lowercase()).collect(),
            checklist: Vec::new(),
            spawned_child_id: None,
            created_at: now,
            updated_at: now,
            completed_at: None,
        };
        self.tasks.lock().unwrap().insert(t.id.clone(), t.clone());
        self.audit(actor, "create_task", t.id.clone());
        Ok(t)
    }

    pub fn get_task(&self, id: &str) -> Option<Task> {
        self.tasks.lock().unwrap().get(id).cloned()
    }

    pub fn list_tasks(&self, list_id: Option<&str>, status: Option<Status>, assignee: Option<&str>) -> Vec<Task> {
        let mut v: Vec<Task> = self.tasks.lock().unwrap().values()
            .filter(|t| list_id.is_none_or(|l| t.list_id == l))
            .filter(|t| status.is_none_or(|s| t.status == s))
            .filter(|t| assignee.is_none_or(|a| t.assignee.as_deref() == Some(a)))
            .cloned().collect();
        v.sort_by(|a, b| b.created_at.cmp(&a.created_at));
        v
    }

    pub fn update_task(&self, id: &str, title: Option<String>, description: Option<String>, priority: Option<Priority>, due_date: Option<NaiveDate>, actor: &str) -> Result<Task, String> {
        let mut tasks = self.tasks.lock().unwrap();
        let t = tasks.get_mut(id).ok_or_else(|| format!("Task not found: {id}"))?;
        if let Some(x) = title { t.title = x; }
        if let Some(x) = description { t.description = x; }
        if let Some(x) = priority { t.priority = x; }
        if due_date.is_some() { t.due_date = due_date; }
        t.updated_at = Utc::now();
        let out = t.clone();
        drop(tasks);
        self.audit(actor, "update_task", id.to_string());
        Ok(out)
    }

    pub fn assign_task(&self, id: &str, assignee: &str, actor: &str) -> Result<Task, String> {
        let mut tasks = self.tasks.lock().unwrap();
        let t = tasks.get_mut(id).ok_or_else(|| format!("Task not found: {id}"))?;
        t.assignee = Some(assignee.to_string());
        t.updated_at = Utc::now();
        let out = t.clone();
        drop(tasks);
        self.audit(actor, "assign_task", format!("{id} -> {assignee}"));
        Ok(out)
    }

    /// Set status with workflow rules: a task can't move to in_progress/done
    /// while it has unfinished dependencies (it is Blocked instead). Completing a
    /// recurring task spawns the next occurrence.
    pub fn set_status(&self, id: &str, status: Status, actor: &str) -> Result<Task, String> {
        // Blocker check for "active" transitions.
        if matches!(status, Status::InProgress | Status::Done) {
            let unmet = self.unmet_dependencies(id);
            if !unmet.is_empty() {
                return Err(format!("task {id} is blocked by unfinished dependencies: {}", unmet.join(", ")));
            }
        }
        let now = Utc::now();
        let (recurrence, list_id, became_done) = {
            let mut tasks = self.tasks.lock().unwrap();
            let t = tasks.get_mut(id).ok_or_else(|| format!("Task not found: {id}"))?;
            let became_done = status == Status::Done && t.status != Status::Done;
            t.status = status;
            if became_done { t.completed_at = Some(now); }
            t.updated_at = now;
            (t.recurrence, t.list_id.clone(), became_done)
        };
        self.audit(actor, "set_status", format!("{id} -> {status:?}"));

        // Recurrence: spawn the next occurrence and unblock dependents.
        if became_done {
            self.reevaluate_dependents(id);
            if recurrence != Recurrence::None {
                let _ = list_id;
                self.spawn_recurrence(id, recurrence, actor);
            }
        }
        Ok(self.get_task(id).unwrap())
    }

    /// Dependencies of `id` that are not yet Done.
    fn unmet_dependencies(&self, id: &str) -> Vec<String> {
        let tasks = self.tasks.lock().unwrap();
        let Some(t) = tasks.get(id) else { return vec![] };
        t.depends_on.iter().filter(|d| tasks.get(*d).map(|x| x.status != Status::Done).unwrap_or(false)).cloned().collect()
    }

    /// After a task completes, move any dependents that were Blocked but now have
    /// all dependencies satisfied back to Todo.
    fn reevaluate_dependents(&self, completed_id: &str) {
        let dependent_ids: Vec<String> = {
            let tasks = self.tasks.lock().unwrap();
            tasks.values().filter(|t| t.depends_on.iter().any(|d| d == completed_id)).map(|t| t.id.clone()).collect()
        };
        for dep in dependent_ids {
            if self.unmet_dependencies(&dep).is_empty() {
                let mut tasks = self.tasks.lock().unwrap();
                if let Some(t) = tasks.get_mut(&dep) {
                    if t.status == Status::Blocked { t.status = Status::Todo; t.updated_at = Utc::now(); }
                }
            }
        }
    }

    fn spawn_recurrence(&self, id: &str, recurrence: Recurrence, actor: &str) {
        let parent = match self.get_task(id) { Some(t) => t, None => return };
        let next_due = parent.due_date.map(|d| match recurrence {
            Recurrence::Daily => d + Duration::days(1),
            Recurrence::Weekly => d + Duration::days(7),
            Recurrence::Monthly => d + Duration::days(30),
            Recurrence::None => d,
        });
        let now = Utc::now();
        let child = Task {
            id: self.next("TSK"),
            list_id: parent.list_id.clone(),
            title: parent.title.clone(),
            description: parent.description.clone(),
            status: Status::Todo,
            priority: parent.priority,
            assignee: parent.assignee.clone(),
            due_date: next_due,
            depends_on: Vec::new(),
            recurrence,
            tags: parent.tags.clone(),
            checklist: parent.checklist.iter().map(|c| ChecklistItem { text: c.text.clone(), done: false }).collect(),
            spawned_child_id: None,
            created_at: now,
            updated_at: now,
            completed_at: None,
        };
        let child_id = child.id.clone();
        self.tasks.lock().unwrap().insert(child_id.clone(), child);
        if let Some(p) = self.tasks.lock().unwrap().get_mut(id) { p.spawned_child_id = Some(child_id.clone()); }
        self.audit(actor, "spawn_recurrence", format!("{id} -> {child_id}"));
    }

    /// Add a dependency edge with cycle prevention.
    pub fn add_dependency(&self, task_id: &str, depends_on: &str, actor: &str) -> Result<Task, String> {
        if task_id == depends_on { return Err("a task cannot depend on itself".into()); }
        {
            let tasks = self.tasks.lock().unwrap();
            if !tasks.contains_key(task_id) { return Err(format!("Task not found: {task_id}")); }
            if !tasks.contains_key(depends_on) { return Err(format!("Task not found: {depends_on}")); }
        }
        // Adding task_id -> depends_on creates a cycle if task_id is reachable from depends_on.
        if self.depends_reaches(depends_on, task_id) {
            return Err(format!("adding dependency would create a cycle ({task_id} <-> {depends_on})"));
        }
        let mut tasks = self.tasks.lock().unwrap();
        let t = tasks.get_mut(task_id).unwrap();
        if !t.depends_on.contains(&depends_on.to_string()) { t.depends_on.push(depends_on.to_string()); }
        // If the dependency is unfinished, mark this task blocked.
        let dep_done = tasks.get(depends_on).map(|d| d.status == Status::Done).unwrap_or(false);
        let t = tasks.get_mut(task_id).unwrap();
        if !dep_done && matches!(t.status, Status::Todo | Status::InProgress) { t.status = Status::Blocked; }
        t.updated_at = Utc::now();
        let out = t.clone();
        drop(tasks);
        self.audit(actor, "add_dependency", format!("{task_id} depends on {depends_on}"));
        Ok(out)
    }

    /// Whether `from` can reach `target` by following depends_on edges.
    fn depends_reaches(&self, from: &str, target: &str) -> bool {
        let tasks = self.tasks.lock().unwrap();
        let mut stack = vec![from.to_string()];
        let mut seen = HashSet::new();
        while let Some(cur) = stack.pop() {
            if cur == target { return true; }
            if !seen.insert(cur.clone()) { continue; }
            if let Some(t) = tasks.get(&cur) {
                for d in &t.depends_on { stack.push(d.clone()); }
            }
        }
        false
    }

    // ─── checklist ─────────────────────────────────────────────────────────

    pub fn add_checklist_item(&self, task_id: &str, text: &str, actor: &str) -> Result<Task, String> {
        let mut tasks = self.tasks.lock().unwrap();
        let t = tasks.get_mut(task_id).ok_or_else(|| format!("Task not found: {task_id}"))?;
        t.checklist.push(ChecklistItem { text: text.to_string(), done: false });
        t.updated_at = Utc::now();
        let out = t.clone();
        drop(tasks);
        self.audit(actor, "add_checklist_item", task_id.to_string());
        Ok(out)
    }

    pub fn set_checklist_item(&self, task_id: &str, index: usize, done: bool, actor: &str) -> Result<Task, String> {
        let mut tasks = self.tasks.lock().unwrap();
        let t = tasks.get_mut(task_id).ok_or_else(|| format!("Task not found: {task_id}"))?;
        let item = t.checklist.get_mut(index).ok_or_else(|| format!("checklist index {index} out of range"))?;
        item.done = done;
        t.updated_at = Utc::now();
        let out = t.clone();
        drop(tasks);
        self.audit(actor, "set_checklist_item", format!("{task_id}[{index}]={done}"));
        Ok(out)
    }

    // ─── comments ────────────────────────────────────────────────────────

    pub fn add_comment(&self, task_id: &str, author: &str, body: &str, actor: &str) -> Result<Comment, String> {
        if self.get_task(task_id).is_none() { return Err(format!("Task not found: {task_id}")); }
        let c = Comment { id: self.next("CMT"), task_id: task_id.to_string(), author: author.to_string(), body: body.to_string(), at: Utc::now() };
        self.comments.lock().unwrap().push(c.clone());
        self.audit(actor, "add_comment", task_id.to_string());
        Ok(c)
    }

    pub fn comments_for(&self, task_id: &str) -> Vec<Comment> {
        let mut v: Vec<Comment> = self.comments.lock().unwrap().iter().filter(|c| c.task_id == task_id).cloned().collect();
        v.sort_by(|a, b| a.at.cmp(&b.at));
        v
    }

    // ─── destructive / bulk (gated) ──────────────────────────────────────

    /// Delete a task. Gated. Refuses if other tasks depend on it.
    pub fn delete_task(&self, id: &str, actor: &str) -> Result<(), String> {
        let dependents: Vec<String> = {
            let tasks = self.tasks.lock().unwrap();
            if !tasks.contains_key(id) { return Err(format!("Task not found: {id}")); }
            tasks.values().filter(|t| t.depends_on.iter().any(|d| d == id)).map(|t| t.id.clone()).collect()
        };
        if !dependents.is_empty() {
            return Err(format!("cannot delete {id}: {} task(s) depend on it ({})", dependents.len(), dependents.join(", ")));
        }
        self.tasks.lock().unwrap().remove(id);
        self.comments.lock().unwrap().retain(|c| c.task_id != id);
        self.audit(actor, "delete_task", id.to_string());
        Ok(())
    }

    /// Bulk-reassign all of one assignee's open tasks to another. Gated.
    pub fn bulk_reassign(&self, from: &str, to: &str, actor: &str) -> Result<u64, String> {
        let mut tasks = self.tasks.lock().unwrap();
        let mut n = 0u64;
        for t in tasks.values_mut().filter(|t| t.assignee.as_deref() == Some(from) && !matches!(t.status, Status::Done | Status::Cancelled)) {
            t.assignee = Some(to.to_string());
            t.updated_at = Utc::now();
            n += 1;
        }
        drop(tasks);
        self.audit(actor, "bulk_reassign", format!("{from} -> {to} ({n})"));
        Ok(n)
    }

    // ─── analytics ─────────────────────────────────────────────────────────

    /// Overdue tasks (due before today, not done/cancelled), most overdue first.
    pub fn overdue(&self, list_id: Option<&str>) -> serde_json::Value {
        let today = Utc::now().date_naive();
        let tasks = self.tasks.lock().unwrap();
        let mut rows: Vec<serde_json::Value> = tasks.values()
            .filter(|t| list_id.is_none_or(|l| t.list_id == l))
            .filter(|t| !matches!(t.status, Status::Done | Status::Cancelled))
            .filter(|t| t.due_date.is_some_and(|d| d < today))
            .map(|t| serde_json::json!({
                "task_id": t.id, "title": t.title, "assignee": t.assignee,
                "due_date": t.due_date, "days_overdue": (today - t.due_date.unwrap()).num_days(),
                "priority": t.priority, "status": t.status,
            }))
            .collect();
        rows.sort_by(|a, b| b["days_overdue"].as_i64().cmp(&a["days_overdue"].as_i64()));
        serde_json::json!({"count": rows.len(), "overdue": rows})
    }

    /// Workload: open task counts per assignee (and unassigned).
    pub fn workload(&self) -> serde_json::Value {
        let tasks = self.tasks.lock().unwrap();
        let mut counts: HashMap<String, u64> = HashMap::new();
        for t in tasks.values().filter(|t| !matches!(t.status, Status::Done | Status::Cancelled)) {
            *counts.entry(t.assignee.clone().unwrap_or_else(|| "unassigned".into())).or_insert(0) += 1;
        }
        serde_json::json!({"open_by_assignee": counts})
    }

    /// List summary: counts by status + completion %.
    pub fn list_summary(&self, list_id: &str) -> Option<serde_json::Value> {
        let l = self.get_list(list_id)?;
        let tasks = self.tasks.lock().unwrap();
        let rel: Vec<&Task> = tasks.values().filter(|t| t.list_id == list_id).collect();
        let total = rel.len();
        let mut by_status: HashMap<String, u64> = HashMap::new();
        for t in &rel { *by_status.entry(format!("{:?}", t.status).to_lowercase()).or_insert(0) += 1; }
        let done = rel.iter().filter(|t| t.status == Status::Done).count();
        let pct = if total > 0 { (done as f64 / total as f64 * 1000.0).round()/10.0 } else { 0.0 };
        Some(serde_json::json!({
            "list_id": list_id, "name": l.name, "total": total,
            "by_status": by_status, "completion_pct": pct,
        }))
    }

    pub fn audit_log(&self, limit: usize) -> Vec<AuditEntry> {
        let log = self.audit_log.lock().unwrap();
        log.iter().rev().take(limit).cloned().collect()
    }

    // ─── seed ────────────────────────────────────────────────────────────

    fn seed(&self) {
        let today = Utc::now().date_naive();

        // Store-ops opening checklist with a dependency chain + a recurring task.
        let ops = self.create_list("Store Opening Checklist", "store-ops", "manager.dana", "system");
        let unlock = self.create_task(&ops.id, "Unlock and disarm alarm", "Open the store", Priority::High, Some("opener.sam".into()), Some(today), Recurrence::Daily, vec!["opening".into()], "system").unwrap();
        let count = self.create_task(&ops.id, "Count register float", "Verify $200 starting cash", Priority::High, Some("opener.sam".into()), Some(today), Recurrence::Daily, vec!["cash".into()], "system").unwrap();
        // count depends on unlock
        self.add_dependency(&count.id, &unlock.id, "system").ok();
        let _restock = self.create_task(&ops.id, "Restock front displays", "Refill shelves from back stock", Priority::Normal, Some("clerk.lee".into()), Some(today), Recurrence::None, vec!["merch".into()], "system").unwrap();
        // an overdue task
        let od = self.create_task(&ops.id, "Replace expired promo signage", "Swap out last month's signage", Priority::Normal, Some("clerk.lee".into()), Some(today - Duration::days(3)), Recurrence::None, vec!["merch".into()], "system").unwrap();
        let _ = od;

        // A second list for facilities.
        let fac = self.create_list("Facilities", "facilities", "manager.dana", "system");
        self.create_task(&fac.id, "Monthly HVAC filter change", "Replace filters", Priority::Low, None, Some(today + Duration::days(10)), Recurrence::Monthly, vec!["maintenance".into()], "system").ok();
    }
}
