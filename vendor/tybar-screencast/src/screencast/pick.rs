use super::*;

pub(super) async fn select(
    conn: &Connection,
    types: u32,
    multiple: bool,
    path: &str,
    request: &Request,
    closed: &mut watch::Receiver<bool>,
) -> anyhow::Result<Vec<CaptureTarget>> {
    let mut sources = Vec::new();
    if types & 1 != 0 {
        for o in niri_ipc::list_outputs()? {
            sources.push((
                format!(
                    "Display · {} · {}×{}",
                    o.name, o.logical.width, o.logical.height
                ),
                CaptureTarget::Monitor(o.name),
            ));
        }
    }
    if types & 2 != 0 {
        if dynamic_cast_window(conn).await.is_ok() {
            sources.push(("Niri Dynamic Cast Target".into(), CaptureTarget::Dynamic));
        }
        for w in niri_ipc::list_windows()? {
            sources.push((
                format!("Window · {} · {} · #{}", w.app_id, w.title, w.id),
                CaptureTarget::Window(w.id),
            ));
        }
    }
    anyhow::ensure!(!sources.is_empty(), "No matching sources");
    let proxy = zbus::Proxy::new(
        conn,
        "org.freedesktop.impl.portal.desktop.tybar",
        "/org/freedesktop/portal/desktop",
        "io.github.tybar.Pickers",
    )
    .await?;
    let labels: Vec<_> = sources.iter().map(|(label, _)| label.as_str()).collect();
    let args = (path, labels, multiple);
    let response: Option<Vec<String>> = tokio::select! {
        biased;
        _ = request.cancelled() => None,
        _ = wait_for_session_close(closed) => None,
        response = proxy.call("ChooseCast", &args) => Some(response?),
    };
    let Some(selection) = response else {
        let _: zbus::Result<()> = proxy.call("CancelCast", &(path,)).await;
        return Ok(Vec::new());
    };
    anyhow::ensure!(
        multiple || selection.len() <= 1,
        "unexpected multiple selection"
    );
    selection
        .into_iter()
        .map(|label| {
            let i = sources
                .iter()
                .position(|(name, _)| name == &label)
                .ok_or_else(|| anyhow::anyhow!("unknown source"))?;
            Ok(sources.remove(i).1)
        })
        .collect()
}
