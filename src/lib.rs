//! Task MCP Server library surface.
//!
//! A task & work-management platform: task lists, tasks with status workflow,
//! priority and due dates, assignment, dependencies (cycle + blocker detection),
//! recurring tasks, checklists, comments, and workload/overdue analytics — over
//! an audit trail, with gated destructive/bulk writes.

pub mod server;
pub mod store;
pub mod types;
