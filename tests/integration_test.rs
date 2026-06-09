//! Integration tests: status workflow + blocker gating, dependency cycle guard,
//! recurrence spawning, checklist, delete guard, bulk reassign, analytics.

use chrono::{Duration, Utc};
use mcp_task::store::TaskStore;
use mcp_task::types::*;

fn store() -> TaskStore {
    TaskStore::new()
}

fn ops_list(s: &TaskStore) -> String {
    s.list_lists(Some("store-ops")).into_iter().next().unwrap().id
}
fn task_by_title(s: &TaskStore, list: &str, frag: &str) -> String {
    s.list_tasks(Some(list), None, None).into_iter().find(|t| t.title.contains(frag)).unwrap().id
}

#[test]
fn seed_loads() {
    let s = store();
    assert_eq!(s.list_lists(None).len(), 2);
    let ops = ops_list(&s);
    assert!(s.list_tasks(Some(&ops), None, None).len() >= 4);
}

#[test]
fn dependency_blocks_and_unblocks() {
    let s = store();
    let ops = ops_list(&s);
    let unlock = task_by_title(&s, &ops, "Unlock");
    let count = task_by_title(&s, &ops, "Count register");
    // count depends on unlock (seeded) -> blocked
    assert_eq!(s.get_task(&count).unwrap().status, Status::Blocked);
    // can't start count while blocked
    assert!(s.set_status(&count, Status::InProgress, "sam").is_err());
    // complete unlock -> count unblocked to Todo
    s.set_status(&unlock, Status::Done, "sam").unwrap();
    assert_eq!(s.get_task(&count).unwrap().status, Status::Todo);
    // now count can progress
    assert!(s.set_status(&count, Status::InProgress, "sam").is_ok());
}

#[test]
fn dependency_cycle_rejected() {
    let s = store();
    let ops = ops_list(&s);
    let unlock = task_by_title(&s, &ops, "Unlock");
    let count = task_by_title(&s, &ops, "Count register");
    // count already depends on unlock; making unlock depend on count is a cycle
    assert!(s.add_dependency(&unlock, &count, "t").is_err());
    // self-dependency rejected
    assert!(s.add_dependency(&unlock, &unlock, "t").is_err());
}

#[test]
fn completing_recurring_spawns_next() {
    let s = store();
    let ops = ops_list(&s);
    let unlock = task_by_title(&s, &ops, "Unlock"); // daily recurrence
    let before = s.list_tasks(Some(&ops), None, None).len();
    let done = s.set_status(&unlock, Status::Done, "sam").unwrap();
    assert!(done.spawned_child_id.is_some(), "daily task should spawn a child");
    let after = s.list_tasks(Some(&ops), None, None).len();
    assert_eq!(after, before + 1);
    // child due date is +1 day from parent
    let child = s.get_task(done.spawned_child_id.as_ref().unwrap()).unwrap();
    assert_eq!(child.status, Status::Todo);
    assert_eq!(child.due_date, done.due_date.map(|d| d + Duration::days(1)));
}

#[test]
fn checklist_flow() {
    let s = store();
    let ops = ops_list(&s);
    let t = s.create_task(&ops, "Clean", "", Priority::Low, None, None, Recurrence::None, vec![], "m").unwrap();
    s.add_checklist_item(&t.id, "wipe counters", "m").unwrap();
    let updated = s.set_checklist_item(&t.id, 0, true, "m").unwrap();
    assert!(updated.checklist[0].done);
    assert!(s.set_checklist_item(&t.id, 9, true, "m").is_err());
}

#[test]
fn delete_guarded_by_dependents() {
    let s = store();
    let ops = ops_list(&s);
    let unlock = task_by_title(&s, &ops, "Unlock");
    // count depends on unlock -> can't delete unlock
    assert!(s.delete_task(&unlock, "m").is_err());
    // a standalone task deletes fine
    let t = s.create_task(&ops, "Temp", "", Priority::Low, None, None, Recurrence::None, vec![], "m").unwrap();
    assert!(s.delete_task(&t.id, "m").is_ok());
    assert!(s.get_task(&t.id).is_none());
}

#[test]
fn bulk_reassign_moves_open_only() {
    let s = store();
    let ops = ops_list(&s);
    // seeded: opener.sam has unlock + count (open); clerk.lee has restock + overdue
    let n = s.bulk_reassign("clerk.lee", "clerk.morgan", "manager").unwrap();
    assert!(n >= 2);
    assert!(s.list_tasks(None, None, Some("clerk.lee")).iter().all(|t| matches!(t.status, Status::Done | Status::Cancelled)));
    assert!(s.list_tasks(None, None, Some("clerk.morgan")).len() >= 2);
}

#[test]
fn overdue_detection() {
    let s = store();
    let od = s.overdue(None);
    let rows = od["overdue"].as_array().unwrap();
    // seeded "Replace expired promo signage" is 3 days overdue
    assert!(rows.iter().any(|r| r["title"].as_str().unwrap().contains("promo signage")));
    assert!(rows.iter().all(|r| r["days_overdue"].as_i64().unwrap() > 0));
}

#[test]
fn workload_and_summary() {
    let s = store();
    let ops = ops_list(&s);
    let wl = s.workload();
    assert!(wl["open_by_assignee"].as_object().unwrap().contains_key("opener.sam"));
    let sum = s.list_summary(&ops).unwrap();
    assert!(sum["total"].as_u64().unwrap() >= 4);
    assert!(sum["completion_pct"].as_f64().is_some());
}

#[test]
fn create_requires_list() {
    let s = store();
    assert!(s.create_task("LST-nope", "x", "", Priority::Normal, None, None, Recurrence::None, vec![], "m").is_err());
}

#[test]
fn comments() {
    let s = store();
    let ops = ops_list(&s);
    let t = s.create_task(&ops, "C", "", Priority::Low, None, None, Recurrence::None, vec![], "m").unwrap();
    s.add_comment(&t.id, "sam", "started this", "sam").unwrap();
    assert_eq!(s.comments_for(&t.id).len(), 1);
    let _ = Utc::now();
}
