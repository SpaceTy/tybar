mod niri_ipc;
mod screencast;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .init();
    let conn = zbus::Connection::session().await?;
    if let Some(kind @ ("--preview-window" | "--preview-output")) =
        std::env::args().nth(1).as_deref()
    {
        let target = std::env::args()
            .nth(2)
            .ok_or_else(|| anyhow::anyhow!("missing source"))?;
        return screencast::preview(&conn, kind, &target).await;
    }
    screencast::register(&conn).await?;
    conn.request_name("org.freedesktop.impl.portal.desktop.tybar_cast")
        .await?;
    std::future::pending::<()>().await;
    Ok(())
}
