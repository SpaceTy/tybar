mod dispatch;
mod pick;
mod request;

#[cfg(test)]
mod lifecycle_tests;

use std::collections::HashMap;
use std::sync::Arc;

use futures_util::StreamExt;
use request::Request;
use tokio::sync::{watch, Mutex};
use zbus::fdo;
use zbus::interface;
use zbus::zvariant::{Array, ObjectPath, OwnedValue, Signature, Value};
use zbus::Connection;

use crate::niri_ipc;

const MUTTER_SCREENCAST_DEST: &str = "org.gnome.Mutter.ScreenCast";
const MUTTER_SCREENCAST_PATH: &str = "/org/gnome/Mutter/ScreenCast";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CaptureState {
    Created,
    Starting,
    Started,
}

struct ScreenCastInterface {
    state: Arc<Mutex<HashMap<String, CaptureSession>>>,
    conn: Connection,
    operations: Mutex<()>,
}

struct CaptureSession {
    state: CaptureState,
    closed: watch::Sender<bool>,
    niri_session_path: Vec<String>,
    niri_stream_path: Option<String>,
    cursor_mode: u32,
    target: Option<Vec<CaptureTarget>>,
    node_id: u32,
}

#[derive(Clone)]
struct SessionHandler {
    state: Arc<Mutex<HashMap<String, CaptureSession>>>,
    session_id: String,
    conn: Connection,
}

pub async fn register(conn: &Connection) -> zbus::Result<()> {
    conn.object_server()
        .at(
            "/org/freedesktop/portal/desktop",
            dispatch::OrderedScreenCast::new(ScreenCastInterface::new(conn.clone())),
        )
        .await?;
    Ok(())
}

impl ScreenCastInterface {
    fn new(conn: Connection) -> Self {
        Self {
            state: Arc::new(Mutex::new(HashMap::new())),
            conn,
            operations: Mutex::new(()),
        }
    }

    fn session_handler(&self, session_id: &str) -> SessionHandler {
        SessionHandler {
            state: self.state.clone(),
            session_id: session_id.to_string(),
            conn: self.conn.clone(),
        }
    }
}

impl SessionHandler {
    async fn terminate(&self, compositor_closed: bool) {
        // Removing the state elects a single closer, including when the client
        // and compositor end the session concurrently.
        let Some(session) = self.state.lock().await.remove(&self.session_id) else {
            return;
        };
        session.closed.send_replace(true);

        if compositor_closed {
            match zbus::object_server::SignalEmitter::new(&self.conn, self.session_id.as_str()) {
                Ok(emitter) => {
                    if let Err(e) = Self::closed(&emitter).await {
                        tracing::warn!("failed to emit Session.Closed: {e}");
                    }
                }
                Err(e) => tracing::warn!("invalid session signal path: {e}"),
            }
        }
        for path in &session.niri_session_path {
            if !compositor_closed || session.niri_session_path.len() > 1 {
                stop_niri_session(&self.conn, path).await;
            }
        }

        if let Err(e) = self
            .conn
            .object_server()
            .remove::<SessionHandler, _>(self.session_id.as_str())
            .await
        {
            tracing::debug!("failed to unregister session {}: {e}", self.session_id);
        }
    }
}

#[interface(name = "org.freedesktop.impl.portal.Session")]
impl SessionHandler {
    #[zbus(property, name = "version")]
    fn version(&self) -> u32 {
        1
    }

    async fn close(&self) -> fdo::Result<()> {
        tracing::info!("Session.Close: session={}", self.session_id);
        self.terminate(false).await;
        Ok(())
    }

    #[zbus(signal)]
    async fn closed(emitter: &zbus::object_server::SignalEmitter<'_>) -> zbus::Result<()>;
}

#[interface(name = "org.freedesktop.impl.portal.ScreenCast")]
impl ScreenCastInterface {
    // Version 4 introduced persistence/restore_data. We intentionally advertise
    // v3 until those semantics are implemented rather than claiming support.
    #[zbus(property, name = "version")]
    fn version_prop(&self) -> u32 {
        3
    }

    #[zbus(property)]
    fn available_source_types(&self) -> u32 {
        3
    }

    #[zbus(property)]
    fn available_cursor_modes(&self) -> u32 {
        1 | 2 | 4
    }

    async fn create_session(
        &self,
        handle: ObjectPath<'_>,
        session_handle: ObjectPath<'_>,
        _app_id: &str,
        _options: HashMap<String, OwnedValue>,
    ) -> fdo::Result<(u32, HashMap<String, OwnedValue>)> {
        tracing::info!("CreateSession: session={}", session_handle);
        let request = Request::pending(&self.conn, handle).await?;
        let _operation = self.operations.lock().await;
        let handler = self.session_handler(session_handle.as_str());
        let result = async {
            let mut sessions = self.state.lock().await;
            if !self
                .conn
                .object_server()
                .at(session_handle.clone(), handler.clone())
                .await
                .map_err(|e| fdo::Error::Failed(format!("register session: {e}")))?
            {
                return Err(fdo::Error::Failed("session path already registered".into()));
            }
            sessions.insert(
                session_handle.to_string(),
                CaptureSession {
                    state: CaptureState::Created,
                    closed: watch::channel(false).0,
                    niri_session_path: Vec::new(),
                    niri_stream_path: None,
                    // XDG ScreenCast defaults cursor_mode to Hidden.
                    cursor_mode: 0,
                    target: None,
                    node_id: 0,
                },
            );
            Ok((0, HashMap::new()))
        }
        .await;
        if request.finish().await {
            if result.is_ok() {
                handler.terminate(false).await;
            }
            return Ok((1, HashMap::new()));
        }
        result
    }

    async fn select_sources(
        &self,
        request_handle: ObjectPath<'_>,
        session_handle: ObjectPath<'_>,
        _app_id: &str,
        options: HashMap<String, OwnedValue>,
    ) -> fdo::Result<(u32, HashMap<String, OwnedValue>)> {
        tracing::info!("SelectSources: session={}", session_handle);
        let request = Request::pending(&self.conn, request_handle).await?;
        let _operation = self.operations.lock().await;
        let result = async {
            let requested_types = normalize_source_types(options.get("types").and_then(value_u32))
                .ok_or_else(|| {
                    fdo::Error::InvalidArgs("no supported source type requested".into())
                })?;
            let cursor_niri = portal_cursor_to_niri(options.get("cursor_mode").and_then(value_u32));

            let mut session_closed;
            {
                let mut state = self.state.lock().await;
                let session = state.get_mut(session_handle.as_str()).ok_or_else(|| {
                    fdo::Error::Failed(format!("session {} not found", session_handle))
                })?;
                if session.state != CaptureState::Created {
                    return Err(fdo::Error::Failed(
                        "cannot select sources after Start".into(),
                    ));
                }
                session.cursor_mode = cursor_niri;
                session.target = None;
                session_closed = session.closed.subscribe();
            }
            let multiple = options
                .get("multiple")
                .and_then(|v| bool::try_from(v).ok())
                .unwrap_or(false);
            let targets = pick::select(
                &self.conn,
                requested_types,
                multiple,
                session_handle.as_str(),
                &request,
                &mut session_closed,
            )
            .await
            .map_err(|e| fdo::Error::Failed(e.to_string()))?;
            if targets.is_empty() {
                return Ok((1, HashMap::new()));
            }
            let mut state = self.state.lock().await;
            let Some(session) = state.get_mut(session_handle.as_str()) else {
                return Ok((1, HashMap::new()));
            };
            session.target = Some(targets);
            Ok((0, select_sources_results(self.available_source_types())))
        }
        .await;
        if request.finish().await {
            return Ok((1, HashMap::new()));
        }
        result
    }

    async fn start(
        &self,
        request_handle: ObjectPath<'_>,
        session_handle: ObjectPath<'_>,
        _app_id: &str,
        _parent_window: &str,
        _options: HashMap<String, OwnedValue>,
    ) -> fdo::Result<(u32, HashMap<String, OwnedValue>)> {
        tracing::info!("Start: session={}", session_handle);
        let request = Request::pending(&self.conn, request_handle).await?;
        let _operation = self.operations.lock().await;
        let handler = self.session_handler(session_handle.as_str());
        let result = async {
            let conn = &self.conn;
            let (target, cursor_mode, mut session_closed) = {
                let mut sessions = self.state.lock().await;
                let session = sessions.get_mut(session_handle.as_str()).ok_or_else(|| {
                    fdo::Error::Failed(format!("session {} not found", session_handle))
                })?;
                let target = session
                    .target
                    .clone()
                    .ok_or_else(|| fdo::Error::Failed("no source selected".into()))?;

                match session.state {
                    CaptureState::Created => session.state = CaptureState::Starting,
                    CaptureState::Starting => {
                        return Err(fdo::Error::Failed("session is already starting".into()))
                    }
                    CaptureState::Started => {
                        return Err(fdo::Error::Failed("session already started".into()))
                    }
                }

                (target, session.cursor_mode, session.closed.subscribe())
            };
            // A dynamic stream can wait indefinitely for user selection. Other
            // sessions must remain usable while this one is starting.
            drop(_operation);

            let mut streams = Array::new(&Signature::from_bytes(b"(ua{sv})").unwrap());
            for target in target {
                let attempt = start_capture(
                    conn,
                    &target,
                    cursor_mode,
                    false,
                    &request,
                    &mut session_closed,
                )
                .await;

                let StartedCapture {
                    session_path: niri_session,
                    stream_path: niri_stream,
                    node_id,
                    size,
                    mut closed,
                } = match attempt {
                    Ok(Some(value)) => value,
                    Ok(None) => {
                        handler.terminate(false).await;
                        return Ok((1, HashMap::new()));
                    }
                    Err(e) => {
                        handler.terminate(false).await;
                        return Err(fdo::Error::Failed(format!("start: {e}")));
                    }
                };

                let committed = {
                    let mut sessions = self.state.lock().await;
                    if let Some(session) = sessions.get_mut(session_handle.as_str()) {
                        if session.state == CaptureState::Starting {
                            session.niri_session_path.push(niri_session.clone());
                            session.niri_stream_path = Some(niri_stream);
                            session.node_id = node_id;
                            true
                        } else {
                            false
                        }
                    } else {
                        false
                    }
                };

                if !committed {
                    stop_niri_session(conn, &niri_session).await;
                    return Err(fdo::Error::Failed("session closed while starting".into()));
                }

                let monitor = handler.clone();
                let mut session_closed = session_closed.clone();
                tokio::spawn(async move {
                    tokio::select! {
                        biased;
                        _ = wait_for_session_close(&mut session_closed) => {}
                        _ = closed.next() => monitor.terminate(true).await,
                    }
                });

                tracing::info!("node={} size={:?} target={:?}", node_id, size, target);

                let mut stream_properties: HashMap<String, Value<'_>> = HashMap::new();
                stream_properties.insert(
                    "source_type".into(),
                    Value::from(if matches!(target, CaptureTarget::Monitor(_)) {
                        1u32
                    } else {
                        2u32
                    }),
                );
                if let Some((width, height)) = size {
                    stream_properties
                        .insert("size".into(), Value::from((width as i32, height as i32)));
                }

                let stream_value: Value<'_> = (node_id, stream_properties).into();
                streams.append(stream_value).unwrap();
            }
            let mut sessions = self.state.lock().await;
            let Some(session) = sessions.get_mut(session_handle.as_str()) else {
                return Ok((1, HashMap::new()));
            };
            session.state = CaptureState::Started;
            let mut results = HashMap::new();
            results.insert(
                "streams".into(),
                Value::Array(streams).try_to_owned().unwrap(),
            );
            Ok((0, results))
        }
        .await;
        if request.finish().await {
            handler.terminate(false).await;
            return Ok((1, HashMap::new()));
        }
        result
    }
}

fn value_u32(v: &OwnedValue) -> Option<u32> {
    let value: &Value<'_> = v;
    match value {
        Value::U32(value) => Some(*value),
        _ => None,
    }
}

fn normalize_source_types(value: Option<u32>) -> Option<u32> {
    let supported = value.unwrap_or(1) & 3;
    (supported != 0).then_some(supported)
}

// Portal: 1=Hidden, 2=Embedded, 4=Metadata.
// Mutter/niri: 0=Hidden, 1=Embedded, 2=Metadata.
fn portal_cursor_to_niri(value: Option<u32>) -> u32 {
    match value {
        Some(2) => 1,
        Some(4) => 2,
        // Hidden is the protocol default, including for absent/invalid values.
        _ => 0,
    }
}

fn select_sources_results(source_types: u32) -> HashMap<String, OwnedValue> {
    let mut results = HashMap::new();
    results.insert(
        "available_source_types".into(),
        OwnedValue::from(source_types),
    );
    results.insert("available_cursor_modes".into(), OwnedValue::from(7u32));
    results
}

async fn wait_for_session_close(receiver: &mut watch::Receiver<bool>) {
    let _ = receiver.wait_for(|closed| *closed).await;
}

struct StartedCapture {
    session_path: String,
    stream_path: String,
    node_id: u32,
    size: Option<(u32, u32)>,
    closed: zbus::proxy::SignalStream<'static>,
}

#[derive(Debug, Clone)]
enum CaptureTarget {
    Monitor(String),
    Window(u64),
    Dynamic,
}

async fn start_capture(
    conn: &Connection,
    target: &CaptureTarget,
    cursor_mode: u32,
    auto_select_monitor: bool,
    request: &Request,
    session_closed: &mut watch::Receiver<bool>,
) -> anyhow::Result<Option<StartedCapture>> {
    let niri_session = create_niri_session(conn).await?;

    let attempt = async {
        // Subscribe before Start: a short-lived window may close before the
        // PipeWire node arrives, or immediately after it.
        let proxy = zbus::Proxy::new(
            conn,
            MUTTER_SCREENCAST_DEST,
            niri_session.as_str(),
            "org.gnome.Mutter.ScreenCast.Session",
        )
        .await?;
        let mut closed = proxy.receive_signal("Closed").await?;
        let capture = async {
            let (stream, size) = match target {
                CaptureTarget::Dynamic => {
                    let id = dynamic_cast_window(conn).await?;
                    let stream = record_niri_window(conn, &niri_session, id, cursor_mode).await?;
                    (stream, None)
                }
                CaptureTarget::Window(window_id) => {
                    let stream =
                        record_niri_window(conn, &niri_session, *window_id, cursor_mode).await?;
                    (stream, get_window_size(*window_id))
                }
                CaptureTarget::Monitor(output_name) => {
                    let stream =
                        record_niri_monitor(conn, &niri_session, output_name, cursor_mode).await?;
                    (stream, get_output_size(output_name))
                }
            };

            let node_id = start_and_get_node_id(
                conn,
                &niri_session,
                &stream,
                matches!(target, CaptureTarget::Dynamic),
                auto_select_monitor,
            )
            .await?;
            Ok::<_, anyhow::Error>((stream, node_id, size))
        };
        tokio::select! {
            biased;
            _ = request.cancelled() => Ok(None),
            _ = wait_for_session_close(session_closed) => Ok(None),
            _ = closed.next() => anyhow::bail!("compositor session closed while starting"),
            result = capture => {
                let (stream_path, node_id, size) = result?;
                Ok(Some(StartedCapture {
                    session_path: niri_session.clone(),
                    stream_path,
                    node_id,
                    size,
                    closed,
                }))
            }
        }
    }
    .await;

    if !matches!(attempt, Ok(Some(_))) {
        stop_niri_session(conn, &niri_session).await;
    }
    attempt
}

async fn stop_niri_session(conn: &Connection, session_path: &str) {
    if let Err(e) = conn
        .call_method(
            Some(MUTTER_SCREENCAST_DEST),
            session_path,
            Some("org.gnome.Mutter.ScreenCast.Session"),
            "Stop",
            &(),
        )
        .await
    {
        tracing::debug!("failed to stop screencast session {session_path}: {e}");
    }
}

async fn create_niri_session(conn: &Connection) -> anyhow::Result<String> {
    let msg = conn
        .call_method(
            Some(MUTTER_SCREENCAST_DEST),
            MUTTER_SCREENCAST_PATH,
            Some("org.gnome.Mutter.ScreenCast"),
            "CreateSession",
            &HashMap::<&str, OwnedValue>::new(),
        )
        .await?;
    let body = msg.body();
    let path: ObjectPath<'_> = body.deserialize()?;
    Ok(path.as_str().to_string())
}

async fn record_niri_monitor(
    conn: &Connection,
    session_path: &str,
    monitor: &str,
    cursor_mode: u32,
) -> anyhow::Result<String> {
    let mut options: HashMap<&str, OwnedValue> = HashMap::new();
    options.insert("cursor-mode", OwnedValue::from(cursor_mode));
    let msg = conn
        .call_method(
            Some(MUTTER_SCREENCAST_DEST),
            session_path,
            Some("org.gnome.Mutter.ScreenCast.Session"),
            "RecordMonitor",
            &(monitor, options),
        )
        .await?;
    let body = msg.body();
    let path: ObjectPath<'_> = body.deserialize()?;
    Ok(path.as_str().to_string())
}

async fn record_niri_window(
    conn: &Connection,
    session_path: &str,
    window_id: u64,
    cursor_mode: u32,
) -> anyhow::Result<String> {
    let mut options: HashMap<&str, OwnedValue> = HashMap::new();
    options.insert("cursor-mode", OwnedValue::from(cursor_mode));
    options.insert("window-id", OwnedValue::from(window_id));
    let msg = conn
        .call_method(
            Some(MUTTER_SCREENCAST_DEST),
            session_path,
            Some("org.gnome.Mutter.ScreenCast.Session"),
            "RecordWindow",
            &options,
        )
        .await?;
    let body = msg.body();
    let path: ObjectPath<'_> = body.deserialize()?;
    Ok(path.as_str().to_string())
}

async fn dynamic_cast_window(conn: &Connection) -> anyhow::Result<u64> {
    let reply = conn
        .call_method(
            Some("org.gnome.Shell.Introspect"),
            "/org/gnome/Shell/Introspect",
            Some("org.gnome.Shell.Introspect"),
            "GetWindows",
            &(),
        )
        .await?;
    let windows: HashMap<u64, HashMap<String, OwnedValue>> = reply.body().deserialize()?;
    let mut matches = windows.into_iter().filter_map(|(id, props)| {
        let title = props.get("title").and_then(|v| <&str>::try_from(v).ok());
        let app_id = props.get("app-id").and_then(|v| <&str>::try_from(v).ok());
        (title == Some("niri Dynamic Cast Target") && app_id == Some("rs.bxt.niri.desktop"))
            .then_some(id)
    });
    let id = matches
        .next()
        .ok_or_else(|| anyhow::anyhow!("Niri Dynamic Cast Target is unavailable"))?;
    anyhow::ensure!(
        matches.next().is_none(),
        "ambiguous Niri Dynamic Cast Target"
    );
    Ok(id)
}

async fn start_and_get_node_id(
    conn: &Connection,
    session_path: &str,
    stream_path: &str,
    dynamic_cast: bool,
    auto_select_monitor: bool,
) -> anyhow::Result<u32> {
    use futures_util::StreamExt;
    use tokio::time::timeout;
    use zbus::proxy::Proxy;

    let proxy = Proxy::new(
        conn,
        MUTTER_SCREENCAST_DEST,
        stream_path,
        "org.gnome.Mutter.ScreenCast.Stream",
    )
    .await?;
    let mut signal = proxy.receive_signal("PipeWireStreamAdded").await?;

    conn.call_method(
        Some(MUTTER_SCREENCAST_DEST),
        session_path,
        Some("org.gnome.Mutter.ScreenCast.Session"),
        "Start",
        &(),
    )
    .await?;

    if dynamic_cast && auto_select_monitor {
        // Start queues the pending cast before returning. Niri runs IPC actions
        // at idle, after queued compositor events, so selection must follow Start.
        timeout(
            std::time::Duration::from_secs(10),
            niri_ipc::set_dynamic_cast_monitor(),
        )
        .await
        .map_err(|_| anyhow::anyhow!("timeout selecting the dynamic cast monitor"))??;
    }

    // Niri does not publish a dynamic stream until the user chooses its first
    // target. The outer capture select still handles request/session closure.
    let node = if dynamic_cast && !auto_select_monitor {
        signal.next().await
    } else {
        timeout(std::time::Duration::from_secs(10), signal.next())
            .await
            .map_err(|_| anyhow::anyhow!("timeout waiting for PipeWire node"))?
    };
    match node {
        Some(msg) => {
            let (node_id,): (u32,) = msg.body().deserialize()?;
            Ok(node_id)
        }
        None => anyhow::bail!("signal stream ended"),
    }
}

fn get_window_size(window_id: u64) -> Option<(u32, u32)> {
    niri_ipc::list_windows()
        .ok()?
        .into_iter()
        .find_map(|window| {
            (window.id == window_id)
                .then(|| positive_size(window.size.width, window.size.height))?
        })
}

fn get_output_size(output_name: &str) -> Option<(u32, u32)> {
    niri_ipc::list_outputs()
        .ok()?
        .into_iter()
        .find_map(|output| {
            (output.name == output_name)
                .then(|| positive_size(output.logical.width, output.logical.height))?
        })
}

fn positive_size(width: i32, height: i32) -> Option<(u32, u32)> {
    if width > 0 && height > 0 {
        Some((width as u32, height as u32))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_types_use_portal_types_option_semantics() {
        assert_eq!(normalize_source_types(None), Some(1));
        assert_eq!(normalize_source_types(Some(1)), Some(1));
        assert_eq!(normalize_source_types(Some(2)), Some(2));
        assert_eq!(normalize_source_types(Some(3)), Some(3));
        assert_eq!(normalize_source_types(Some(0)), None);
        assert_eq!(normalize_source_types(Some(4)), None);
        assert_eq!(normalize_source_types(Some(5)), Some(1));
    }

    #[test]
    fn cursor_defaults_to_hidden() {
        assert_eq!(portal_cursor_to_niri(None), 0);
        assert_eq!(portal_cursor_to_niri(Some(1)), 0);
        assert_eq!(portal_cursor_to_niri(Some(2)), 1);
        assert_eq!(portal_cursor_to_niri(Some(4)), 2);
        assert_eq!(portal_cursor_to_niri(Some(99)), 0);
    }

    #[test]
    fn invalid_sizes_are_not_exposed_as_wrapped_u32() {
        assert_eq!(positive_size(1920, 1080), Some((1920, 1080)));
        assert_eq!(positive_size(0, 1080), None);
        assert_eq!(positive_size(-1, 1080), None);
    }
}

/// Stream local BGRA frames to Tybar. Closing the control pipe ends capture
/// even if the compositor has stopped delivering frames.
pub async fn preview(conn: &Connection, kind: &str, target: &str) -> anyhow::Result<()> {
    use tokio::process::Command;
    let (end, mut closed) = tokio::sync::oneshot::channel();
    std::thread::spawn(move || {
        use std::io::Read;
        let _ = std::io::stdin().read(&mut [0]);
        let _ = end.send(());
    });
    let display = kind == "--preview-output";
    let session = match create_niri_session(conn).await {
        Ok(session) => session,
        Err(_) if display => {
            let mut recorder = Command::new("wf-recorder");
            recorder.args(["-o",target,"-m","rawvideo","-c","rawvideo","-x","bgra","-F",
                "fps=10,scale=480:270:force_original_aspect_ratio=decrease,pad=480:270:(ow-iw)/2:(oh-ih)/2",
                "-f","pipe:1"]);
            return run_preview(recorder, &mut closed).await;
        }
        Err(e) => return Err(e),
    };
    let result = async {
        let setup = async {
            let stream = if display {
                record_niri_monitor(conn, &session, target, 0).await?
            } else {
                record_niri_window(conn, &session, target.parse()?, 0).await?
            };
            start_and_get_node_id(conn, &session, &stream, false, false).await
        };
        let node = tokio::select! {
            _ = &mut closed => return Ok(()),
            result = setup => result?,
        };
        let mut gst = Command::new("gst-launch-1.0");
        gst.args([
            "-q",
            "pipewiresrc",
            // Niri can deliver buffers without a PTS. videorate requires one.
            "do-timestamp=true",
            &format!("path={node}"),
            "!",
            "videorate",
            "drop-only=true",
            "max-rate=10",
            "!",
            "videoscale",
            "add-borders=true",
            "!",
            "videoconvert",
            "!",
            "video/x-raw,format=BGRA,width=480,height=270,pixel-aspect-ratio=1/1",
            "!",
            "fdsink",
            "fd=1",
            "sync=false",
        ]);
        run_preview(gst, &mut closed).await
    }
    .await;
    stop_niri_session(conn, &session).await;
    result
}

async fn run_preview(
    mut cmd: tokio::process::Command,
    closed: &mut tokio::sync::oneshot::Receiver<()>,
) -> anyhow::Result<()> {
    let mut child = cmd
        .stdin(std::process::Stdio::null())
        .kill_on_drop(true)
        .spawn()?;
    tokio::select! {
        _ = closed => { child.kill().await?; }
        status = child.wait() => { anyhow::ensure!(status?.success(), "preview stopped"); }
    }
    Ok(())
}
