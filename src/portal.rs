use futures::channel::mpsc;
use std::collections::HashMap;
use std::path::PathBuf;
use tokio::sync::oneshot;
use zbus::zvariant::{ObjectPath, OwnedValue, Value};

pub struct FilePickRequest {
    pub tx: oneshot::Sender<Option<PathBuf>>,
    pub save: bool,
    pub initial_path: Option<PathBuf>,
}

struct FileChooserPortal {
    requests: mpsc::UnboundedSender<FilePickRequest>,
}

fn path_to_file_uri(path: &std::path::Path) -> String {
    let raw = path.to_string_lossy();
    let mut encoded = String::with_capacity(raw.len() + 7);
    encoded.push_str("file://");
    for byte in raw.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'/' | b'-' | b'_' | b'.' | b'~' => {
                encoded.push(byte as char);
            }
            _ => encoded.push_str(&format!("%{byte:02X}")),
        }
    }
    encoded
}

#[zbus::interface(name = "org.freedesktop.impl.portal.FileChooser")]
impl FileChooserPortal {
    async fn open_file(
        &self,
        _handle: ObjectPath<'_>,
        _app_id: &str,
        _parent_window: &str,
        _title: &str,
        _options: HashMap<String, OwnedValue>,
    ) -> (u32, HashMap<String, OwnedValue>) {
        let (tx, rx) = oneshot::channel();
        if self
            .requests
            .unbounded_send(FilePickRequest {
                tx,
                save: false,
                initial_path: None,
            })
            .is_err()
        {
            return (2, HashMap::new());
        }
        match rx.await {
            Ok(Some(path)) => {
                let mut results = HashMap::new();
                let uris = vec![path_to_file_uri(&path)];
                if let Ok(val) = OwnedValue::try_from(Value::from(uris)) {
                    results.insert("uris".to_string(), val);
                }
                (0, results)
            }
            _ => (1, HashMap::new()),
        }
    }

    async fn save_file(
        &self,
        _handle: ObjectPath<'_>,
        _app_id: &str,
        _parent_window: &str,
        _title: &str,
        options: HashMap<String, OwnedValue>,
    ) -> (u32, HashMap<String, OwnedValue>) {
        let folder = options
            .get("current_folder")
            .and_then(|v| Vec::<u8>::try_from(v.try_clone().ok()?).ok())
            .map(|bytes| {
                PathBuf::from(
                    String::from_utf8_lossy(bytes.strip_suffix(&[0]).unwrap_or(&bytes))
                        .into_owned(),
                )
            });
        let name = options
            .get("current_name")
            .and_then(|v| String::try_from(v.try_clone().ok()?).ok());
        let initial_path = match (folder, name) {
            (Some(folder), Some(name)) => Some(folder.join(name)),
            (Some(folder), None) => Some(folder),
            (None, Some(name)) => Some(PathBuf::from(name)),
            (None, None) => None,
        };
        let (tx, rx) = oneshot::channel();
        if self
            .requests
            .unbounded_send(FilePickRequest {
                tx,
                save: true,
                initial_path,
            })
            .is_err()
        {
            return (2, HashMap::new());
        }
        match rx.await {
            Ok(Some(path)) => {
                let mut results = HashMap::new();
                if let Ok(value) = OwnedValue::try_from(Value::from(vec![path_to_file_uri(&path)]))
                {
                    results.insert("uris".to_string(), value);
                }
                (0, results)
            }
            _ => (1, HashMap::new()),
        }
    }

    async fn save_files(
        &self,
        _handle: ObjectPath<'_>,
        _app_id: &str,
        _parent_window: &str,
        _title: &str,
        _options: HashMap<String, OwnedValue>,
    ) -> (u32, HashMap<String, OwnedValue>) {
        (1, HashMap::new())
    }
}

pub fn spawn_file_chooser_portal() -> mpsc::UnboundedReceiver<FilePickRequest> {
    let (tx, rx) = mpsc::unbounded();
    let _ = std::thread::Builder::new()
        .name("tybar-portal".to_string())
        .spawn(move || {
            let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            else {
                eprintln!("Failed to create tokio runtime for tybar file chooser portal");
                return;
            };
            rt.block_on(async move {
                let portal = FileChooserPortal { requests: tx };
                let conn = match zbus::connection::Builder::session() {
                    Ok(b) => b
                        .name("org.freedesktop.impl.portal.desktop.tybar")
                        .ok()
                        .and_then(|b| b.serve_at("/org/freedesktop/portal/desktop", portal).ok()),
                    Err(e) => {
                        eprintln!("Failed to open session D-Bus for tybar portal: {e}");
                        return;
                    }
                };
                let Some(builder) = conn else {
                    eprintln!("Failed to configure tybar file chooser portal on session D-Bus");
                    return;
                };
                match builder.build().await {
                    Ok(_conn) => {
                        std::future::pending::<()>().await;
                    }
                    Err(e) => {
                        eprintln!("Failed to start tybar file chooser portal: {e}");
                    }
                }
            });
        });
    rx
}
