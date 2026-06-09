use mcp_task::server::TaskServer;
use mcp_task::store::TaskStore;
use rmcp::{ServiceExt, transport::stdio};
use std::sync::Arc;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::from_default_env().add_directive("info".parse().unwrap()),
        )
        .init();
    let store = Arc::new(TaskStore::new());
    let server = TaskServer { store };
    let service = server.serve(stdio()).await?;
    service.waiting().await?;
    Ok(())
}
