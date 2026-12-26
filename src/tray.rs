use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;

use anyhow::Result;
use futures::StreamExt;
use gpui::RenderImage;
use image::{Frame, RgbaImage};
use tokio::sync::mpsc;
use zbus::interface;
use zbus::zvariant::{ObjectPath, OwnedValue};
use zbus::{Connection, Proxy};

const WATCHER_SERVICE: &str = "org.kde.StatusNotifierWatcher";
const WATCHER_PATH: &str = "/StatusNotifierWatcher";
const ITEM_INTERFACE: &str = "org.kde.StatusNotifierItem";

#[derive(Debug, Clone)]
pub struct TrayItem {
    pub key: String,
    pub bus_name: String,
    pub object_path: String,
    pub title: String,
    pub icon_name: String,
    pub icon_path: Option<PathBuf>,
    pub icon_pixmap: Option<Arc<RenderImage>>,
    pub status: String,
}

#[derive(Debug, Clone)]
pub enum TrayAction {
    Activate { key: String, x: i32, y: i32 },
    SecondaryActivate { key: String, x: i32, y: i32 },
    ContextMenu { key: String, x: i32, y: i32 },
}

pub struct TrayService {
    items: Arc<Mutex<Vec<TrayItem>>>,
    action_tx: mpsc::UnboundedSender<TrayAction>,
}

impl TrayService {
    pub fn new() -> Result<Self> {
        let items: Arc<Mutex<Vec<TrayItem>>> = Arc::new(Mutex::new(Vec::new()));
        let (action_tx, action_rx) = mpsc::unbounded_channel();

        let items_clone = items.clone();
        thread::Builder::new()
            .name("tybar-tray".to_string())
            .spawn(move || {
                let rt = match tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                {
                    Ok(rt) => rt,
                    Err(err) => {
                        eprintln!("Failed to create tray tokio runtime: {err:#}");
                        return;
                    }
                };
                if let Err(err) = rt.block_on(run_tray_loop(items_clone, action_rx)) {
                    eprintln!("Tray service stopped: {err:#}");
                }
            })?;

        Ok(Self { items, action_tx })
    }

    pub fn items(&self) -> Vec<TrayItem> {
        self.items.lock().map(|g| g.clone()).unwrap_or_default()
    }

    pub fn activate(&self, key: &str, x: i32, y: i32) {
        let _ = self.action_tx.send(TrayAction::Activate {
            key: key.to_string(),
            x,
            y,
        });
    }

    pub fn secondary_activate(&self, key: &str, x: i32, y: i32) {
        let _ = self.action_tx.send(TrayAction::SecondaryActivate {
            key: key.to_string(),
            x,
            y,
        });
    }

    pub fn context_menu(&self, key: &str, x: i32, y: i32) {
        let _ = self.action_tx.send(TrayAction::ContextMenu {
            key: key.to_string(),
            x,
            y,
        });
    }
}

#[derive(Debug, Clone)]
enum WatcherEvent {
    RegisterItem(String),
}

struct StatusNotifierWatcher {
    items: Arc<Mutex<Vec<String>>>,
    hosts: Arc<Mutex<Vec<String>>>,
    event_tx: mpsc::UnboundedSender<WatcherEvent>,
}

#[interface(name = "org.kde.StatusNotifierWatcher")]
impl StatusNotifierWatcher {
    async fn register_status_notifier_item(
        &self,
        service: &str,
        #[zbus(header)] header: zbus::message::Header<'_>,
    ) {
        let key = normalize_item_key(service, header.sender().map(|s| s.as_str()));
        if let Ok(mut items) = self.items.lock() {
            if !items.contains(&key) {
                items.push(key.clone());
            }
        }
        let _ = self.event_tx.send(WatcherEvent::RegisterItem(key));
    }

    async fn register_status_notifier_host(&self, service: &str) {
        if let Ok(mut hosts) = self.hosts.lock() {
            if !hosts.contains(&service.to_string()) {
                hosts.push(service.to_string());
            }
        }
    }

    #[zbus(property)]
    fn registered_status_notifier_items(&self) -> Vec<String> {
        self.items.lock().map(|g| g.clone()).unwrap_or_default()
    }

    #[zbus(property)]
    fn is_status_notifier_host_registered(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn protocol_version(&self) -> i32 {
        0
    }
}

fn normalize_item_key(service: &str, sender: Option<&str>) -> String {
    if service.starts_with('/') {
        if let Some(sender) = sender {
            format!("{sender}{service}")
        } else {
            service.to_string()
        }
    } else if service.contains('/') {
        service.to_string()
    } else {
        format!("{service}/StatusNotifierItem")
    }
}

fn split_item_key(key: &str) -> (String, String) {
    if let Some((bus, path)) = key.split_once('/') {
        (bus.to_string(), format!("/{path}"))
    } else {
        (key.to_string(), "/StatusNotifierItem".to_string())
    }
}

async fn run_tray_loop(
    shared_items: Arc<Mutex<Vec<TrayItem>>>,
    mut action_rx: mpsc::UnboundedReceiver<TrayAction>,
) -> Result<()> {
    let watcher_items = Arc::new(Mutex::new(Vec::<String>::new()));
    let watcher_hosts = Arc::new(Mutex::new(Vec::<String>::new()));
    let (event_tx, mut event_rx) = mpsc::unbounded_channel();

    let host_name = format!("org.kde.StatusNotifierHost-{}-1", std::process::id());
    let conn = zbus::connection::Builder::session()?
        .name(host_name.as_str())?
        .build()
        .await?;

    let is_owner = match conn.request_name(WATCHER_SERVICE).await {
        Ok(()) => {
            let watcher = StatusNotifierWatcher {
                items: watcher_items.clone(),
                hosts: watcher_hosts.clone(),
                event_tx: event_tx.clone(),
            };
            conn.object_server().at(WATCHER_PATH, watcher).await?;
            true
        }
        Err(_) => false,
    };

    let mut item_map: HashMap<String, TrayItem> = HashMap::new();

    if !is_owner {
        // An existing StatusNotifierWatcher is running; register as a host and pull existing items.
        if let Ok(watcher_proxy) =
            Proxy::new(&conn, WATCHER_SERVICE, WATCHER_PATH, WATCHER_SERVICE).await
        {
            let _: Result<(), _> = watcher_proxy
                .call("RegisterStatusNotifierHost", &(host_name.as_str(),))
                .await;
            if let Ok(existing) = watcher_proxy
                .get_property::<Vec<String>>("RegisteredStatusNotifierItems")
                .await
            {
                for raw in existing {
                    let key = normalize_item_key(&raw, None);
                    if let Some(item) = fetch_tray_item(&conn, &key).await {
                        item_map.insert(key, item);
                    }
                }
                publish_items(&shared_items, &item_map);
            }
        }
    }

    // Watch D-Bus NameOwnerChanged to remove items whose owner vanished.
    let dbus_proxy = Proxy::new(
        &conn,
        "org.freedesktop.DBus",
        "/org/freedesktop/DBus",
        "org.freedesktop.DBus",
    )
    .await?;
    let mut name_owner_stream = dbus_proxy.receive_signal("NameOwnerChanged").await?;

    loop {
        tokio::select! {
            Some(event) = event_rx.recv() => {
                match event {
                    WatcherEvent::RegisterItem(key) => {
                        if let Some(item) = fetch_tray_item(&conn, &key).await {
                            item_map.insert(key, item);
                            publish_items(&shared_items, &item_map);
                        }
                    }
                }
            }
            Some(action) = action_rx.recv() => {
                handle_action(&conn, &item_map, action).await;
            }
            Some(msg) = name_owner_stream.next() => {
                if let Ok((name, _old_owner, new_owner)) = msg.body().deserialize::<(String, String, String)>() {
                    if new_owner.is_empty() {
                        let before = item_map.len();
                        item_map.retain(|_, item| item.bus_name != name);
                        if let Ok(mut items) = watcher_items.lock() {
                            items.retain(|k| split_item_key(k).0 != name);
                        }
                        if item_map.len() != before {
                            publish_items(&shared_items, &item_map);
                        }
                    }
                }
            }
            else => break,
        }
    }

    Ok(())
}

fn publish_items(shared_items: &Arc<Mutex<Vec<TrayItem>>>, item_map: &HashMap<String, TrayItem>) {
    let mut items: Vec<TrayItem> = item_map
        .values()
        .filter(|i| i.status != "Passive")
        .cloned()
        .collect();
    items.sort_by(|a, b| a.key.cmp(&b.key));
    if let Ok(mut guard) = shared_items.lock() {
        *guard = items;
    }
}

async fn handle_action(
    conn: &Connection,
    item_map: &HashMap<String, TrayItem>,
    action: TrayAction,
) {
    let (key, method, x, y) = match action {
        TrayAction::Activate { key, x, y } => (key, "Activate", x, y),
        TrayAction::SecondaryActivate { key, x, y } => (key, "SecondaryActivate", x, y),
        TrayAction::ContextMenu { key, x, y } => (key, "ContextMenu", x, y),
    };
    let Some(item) = item_map.get(&key) else {
        return;
    };
    let Ok(path) = ObjectPath::try_from(item.object_path.as_str()) else {
        return;
    };
    let Ok(proxy) = Proxy::new(conn, item.bus_name.as_str(), path, ITEM_INTERFACE).await else {
        return;
    };
    let _: Result<(), _> = proxy.call(method, &(x, y)).await;
}

async fn fetch_tray_item(conn: &Connection, key: &str) -> Option<TrayItem> {
    let (bus_name, object_path) = split_item_key(key);
    let path = ObjectPath::try_from(object_path.as_str()).ok()?;
    let props = Proxy::new(
        conn,
        bus_name.as_str(),
        path,
        "org.freedesktop.DBus.Properties",
    )
    .await
    .ok()?;

    let title = get_string_prop(&props, "Title").await.unwrap_or_default();
    let id = get_string_prop(&props, "Id").await.unwrap_or_default();
    let icon_name = get_string_prop(&props, "IconName").await.unwrap_or_default();
    let icon_theme_path = get_string_prop(&props, "IconThemePath")
        .await
        .unwrap_or_default();
    let status = get_string_prop(&props, "Status")
        .await
        .unwrap_or_else(|| "Active".to_string());

    let display_title = if !title.is_empty() { title } else { id };
    let icon_path = resolve_icon_path(&icon_name, &icon_theme_path);
    let icon_pixmap = if icon_path.is_none() {
        get_icon_pixmap(&props).await
    } else {
        None
    };

    Some(TrayItem {
        key: key.to_string(),
        bus_name,
        object_path,
        title: display_title,
        icon_name,
        icon_path,
        icon_pixmap,
        status,
    })
}

async fn get_string_prop(props: &Proxy<'_>, prop: &str) -> Option<String> {
    let val: OwnedValue = props.call("Get", &(ITEM_INTERFACE, prop)).await.ok()?;
    let s: &str = val.downcast_ref().ok()?;
    Some(s.to_string())
}

async fn get_icon_pixmap(props: &Proxy<'_>) -> Option<Arc<RenderImage>> {
    let val: OwnedValue = props
        .call("Get", &(ITEM_INTERFACE, "IconPixmap"))
        .await
        .ok()?;
    let pixmaps: Vec<(i32, i32, Vec<u8>)> = val.try_into().ok()?;
    let (width, height, argb) = pixmaps
        .into_iter()
        .filter(|(w, h, data)| *w > 0 && *h > 0 && data.len() == (*w as usize) * (*h as usize) * 4)
        .max_by_key(|(w, h, _)| (*w).min(64) * (*h).min(64))?;

    let mut bgra = Vec::with_capacity(argb.len());
    for px in argb.chunks_exact(4) {
        // StatusNotifierItem IconPixmap is ARGB32 (network byte order); GPUI RenderImage expects BGRA.
        bgra.extend_from_slice(&[px[3], px[2], px[1], px[0]]);
    }

    let img_buf = RgbaImage::from_raw(width as u32, height as u32, bgra)?;
    let frame = Frame::new(img_buf);
    Some(Arc::new(RenderImage::new([frame])))
}

fn resolve_icon_path(icon_name: &str, theme_path: &str) -> Option<PathBuf> {
    if icon_name.is_empty() {
        return None;
    }

    let direct = Path::new(icon_name);
    if direct.is_absolute() && direct.is_file() {
        return Some(direct.to_path_buf());
    }

    let mut search_dirs: Vec<PathBuf> = Vec::new();
    if !theme_path.is_empty() {
        search_dirs.push(PathBuf::from(theme_path));
    }
    if let Ok(home) = std::env::var("HOME") {
        search_dirs.push(PathBuf::from(&home).join(".local/share/icons"));
        search_dirs.push(PathBuf::from(&home).join(".icons"));
    }
    search_dirs.push(PathBuf::from("/usr/share/icons/hicolor"));
    search_dirs.push(PathBuf::from("/usr/share/icons"));
    search_dirs.push(PathBuf::from("/usr/share/pixmaps"));

    let exts = ["svg", "png"];
    let sizes = ["scalable", "24x24", "22x22", "32x32", "48x48", "16x16", ""];
    let cats = ["status", "apps", "actions", "devices", ""];

    for dir in &search_dirs {
        for ext in &exts {
            let direct_candidate = dir.join(format!("{icon_name}.{ext}"));
            if direct_candidate.is_file() {
                return Some(direct_candidate);
            }
        }
        for size in &sizes {
            for cat in &cats {
                let sub = if size.is_empty() && cat.is_empty() {
                    dir.clone()
                } else if cat.is_empty() {
                    dir.join(size)
                } else if size.is_empty() {
                    dir.join(cat)
                } else {
                    dir.join(size).join(cat)
                };
                for ext in &exts {
                    let candidate = sub.join(format!("{icon_name}.{ext}"));
                    if candidate.is_file() {
                        return Some(candidate);
                    }
                }
            }
        }
    }

    None
}
