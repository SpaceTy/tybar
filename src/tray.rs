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
const DBUSMENU_INTERFACE: &str = "com.canonical.dbusmenu";

#[derive(Debug, Clone)]
pub struct TrayMenuItem {
    pub id: i32,
    pub label: String,
    pub enabled: bool,
    pub is_separator: bool,
    pub checked: Option<bool>,
    pub children: Vec<TrayMenuItem>,
}

#[derive(Debug, Clone)]
pub struct TrayMenu {
    pub key: String,
    pub x: f32,
    pub items: Vec<TrayMenuItem>,
}

#[derive(Debug, Clone)]
pub struct TrayItem {
    pub key: String,
    pub bus_name: String,
    pub object_path: String,
    pub menu_path: Option<String>,
    pub title: String,
    pub icon_name: String,
    pub icon_path: Option<PathBuf>,
    pub icon_pixmap: Option<Arc<RenderImage>>,
    pub status: String,
}

#[derive(Debug)]
pub enum TrayAction {
    Activate {
        key: String,
        x: i32,
        y: i32,
    },
    SecondaryActivate {
        key: String,
        x: i32,
        y: i32,
    },
    ContextMenu {
        key: String,
        x: i32,
        y: i32,
        reply: futures::channel::oneshot::Sender<TrayMenu>,
    },
    MenuEvent {
        key: String,
        id: i32,
    },
}

pub struct TrayService {
    items: Arc<Mutex<Vec<TrayItem>>>,
    item_subscribers: Arc<Mutex<Vec<futures::channel::mpsc::UnboundedSender<Vec<TrayItem>>>>>,
    action_tx: mpsc::UnboundedSender<TrayAction>,
}

impl TrayService {
    pub fn new() -> Result<Self> {
        let items: Arc<Mutex<Vec<TrayItem>>> = Arc::new(Mutex::new(Vec::new()));
        let item_subscribers: Arc<
            Mutex<Vec<futures::channel::mpsc::UnboundedSender<Vec<TrayItem>>>>,
        > = Arc::new(Mutex::new(Vec::new()));
        let (action_tx, action_rx) = mpsc::unbounded_channel();

        let items_clone = items.clone();
        let subs_clone = item_subscribers.clone();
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
                if let Err(err) = rt.block_on(run_tray_loop(items_clone, subs_clone, action_rx)) {
                    eprintln!("Tray service stopped: {err:#}");
                }
            })?;

        Ok(Self {
            items,
            item_subscribers,
            action_tx,
        })
    }

    pub fn items(&self) -> Vec<TrayItem> {
        self.items.lock().map(|g| g.clone()).unwrap_or_default()
    }

    pub fn subscribe_items(&self) -> futures::channel::mpsc::UnboundedReceiver<Vec<TrayItem>> {
        let (tx, rx) = futures::channel::mpsc::unbounded();
        if let Ok(mut subs) = self.item_subscribers.lock() {
            subs.push(tx);
        }
        rx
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

    pub fn context_menu(
        &self,
        key: &str,
        x: i32,
        y: i32,
    ) -> futures::channel::oneshot::Receiver<TrayMenu> {
        let (tx, rx) = futures::channel::oneshot::channel();
        let _ = self.action_tx.send(TrayAction::ContextMenu {
            key: key.to_string(),
            x,
            y,
            reply: tx,
        });
        rx
    }

    pub fn menu_click(&self, key: &str, id: i32) {
        let _ = self.action_tx.send(TrayAction::MenuEvent {
            key: key.to_string(),
            id,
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
    item_subscribers: Arc<Mutex<Vec<futures::channel::mpsc::UnboundedSender<Vec<TrayItem>>>>>,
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
                publish_items(&shared_items, &item_subscribers, &item_map);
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
                            publish_items(&shared_items, &item_subscribers, &item_map);
                        } else {
                            if let Ok(mut items) = watcher_items.lock() {
                                items.retain(|k| k != &key);
                            }
                            if item_map.remove(&key).is_some() {
                                publish_items(&shared_items, &item_subscribers, &item_map);
                            }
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
                            publish_items(&shared_items, &item_subscribers, &item_map);
                        }
                    }
                }
            }
            else => break,
        }
    }

    Ok(())
}

fn publish_items(
    shared_items: &Arc<Mutex<Vec<TrayItem>>>,
    item_subscribers: &Arc<Mutex<Vec<futures::channel::mpsc::UnboundedSender<Vec<TrayItem>>>>>,
    item_map: &HashMap<String, TrayItem>,
) {
    let mut items: Vec<TrayItem> = item_map
        .values()
        .filter(|i| i.status != "Passive")
        .cloned()
        .collect();
    items.sort_by(|a, b| a.key.cmp(&b.key));
    if let Ok(mut guard) = shared_items.lock() {
        *guard = items.clone();
    }
    if let Ok(mut subs) = item_subscribers.lock() {
        subs.retain(|tx| tx.unbounded_send(items.clone()).is_ok());
    }
}

async fn handle_action(
    conn: &Connection,
    item_map: &HashMap<String, TrayItem>,
    action: TrayAction,
) {
    match action {
        TrayAction::Activate { key, x, y } => {
            call_item_method(conn, item_map, &key, "Activate", x, y).await;
        }
        TrayAction::SecondaryActivate { key, x, y } => {
            call_item_method(conn, item_map, &key, "SecondaryActivate", x, y).await;
        }
        TrayAction::ContextMenu { key, x, y, reply } => {
            if let Some(item) = item_map.get(&key) {
                if let Some(menu_path) = &item.menu_path {
                    if let Some(menu_items) =
                        fetch_dbusmenu_layout(conn, &item.bus_name, menu_path).await
                    {
                        if !menu_items.is_empty() {
                            let _ = reply.send(TrayMenu {
                                key,
                                x: x as f32,
                                items: menu_items,
                            });
                            return;
                        }
                    }
                }
            }
            call_item_method(conn, item_map, &key, "ContextMenu", x, y).await;
        }
        TrayAction::MenuEvent { key, id } => {
            let Some(item) = item_map.get(&key) else {
                return;
            };
            let Some(menu_path) = &item.menu_path else {
                return;
            };
            let Ok(path) = ObjectPath::try_from(menu_path.as_str()) else {
                return;
            };
            let Ok(proxy) = Proxy::new(conn, item.bus_name.as_str(), path, DBUSMENU_INTERFACE).await
            else {
                return;
            };
            let data = zbus::zvariant::Value::from("");
            let _: Result<(), _> = proxy.call("Event", &(id, "clicked", data, 0u32)).await;
        }
    }
}

async fn call_item_method(
    conn: &Connection,
    item_map: &HashMap<String, TrayItem>,
    key: &str,
    method: &str,
    x: i32,
    y: i32,
) {
    let Some(item) = item_map.get(key) else {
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

async fn fetch_dbusmenu_layout(
    conn: &Connection,
    bus_name: &str,
    menu_path: &str,
) -> Option<Vec<TrayMenuItem>> {
    let path = ObjectPath::try_from(menu_path).ok()?;
    let proxy = Proxy::new(conn, bus_name, path, DBUSMENU_INTERFACE)
        .await
        .ok()?;
    let _: Result<bool, _> = proxy.call("AboutToShow", &(0i32,)).await;
    type RawMenuNode = (i32, HashMap<String, OwnedValue>, Vec<OwnedValue>);
    let (_rev, root): (u32, RawMenuNode) = match proxy
        .call("GetLayout", &(0i32, -1i32, Vec::<String>::new()))
        .await
    {
        Ok(res) => res,
        Err(err) => {
            eprintln!("[tray] GetLayout failed for {bus_name}{menu_path}: {err}");
            return None;
        }
    };
    let root_item = parse_menu_node_raw(root)?;
    Some(root_item.children)
}

fn parse_menu_node_raw(
    (id, props, children_raw): (i32, HashMap<String, OwnedValue>, Vec<OwnedValue>),
) -> Option<TrayMenuItem> {
    let mut label = String::new();
    let mut enabled = true;
    let mut visible = true;
    let mut is_separator = false;
    let mut toggle_type = String::new();
    let mut toggle_state: i32 = -1;

    for (key, val) in props {
        match key.as_str() {
            "label" => {
                if let Ok(s) = String::try_from(val) {
                    label = s.replace('_', "");
                }
            }
            "enabled" => {
                if let Ok(b) = bool::try_from(val) {
                    enabled = b;
                }
            }
            "visible" => {
                if let Ok(b) = bool::try_from(val) {
                    visible = b;
                }
            }
            "type" => {
                if let Ok(s) = String::try_from(val) {
                    is_separator = s == "separator";
                }
            }
            "toggle-type" => {
                if let Ok(s) = String::try_from(val) {
                    toggle_type = s;
                }
            }
            "toggle-state" => {
                if let Ok(n) = i32::try_from(val) {
                    toggle_state = n;
                }
            }
            _ => {}
        }
    }

    if !visible {
        return None;
    }

    let checked = if !toggle_type.is_empty() && toggle_state >= 0 {
        Some(toggle_state == 1)
    } else {
        None
    };

    let mut children = Vec::new();
    for child in children_raw {
        if let Ok(raw) = <(i32, HashMap<String, OwnedValue>, Vec<OwnedValue>)>::try_from(child) {
            if let Some(item) = parse_menu_node_raw(raw) {
                children.push(item);
            }
        }
    }

    Some(TrayMenuItem {
        id,
        label,
        enabled,
        is_separator,
        checked,
        children,
    })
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

    // Fetch all properties in a single D-Bus round-trip; fall back to individual Gets if unsupported.
    let all_props: Option<HashMap<String, OwnedValue>> =
        props.call("GetAll", &(ITEM_INTERFACE,)).await.ok();

    let (title, id, icon_name, icon_theme_path, status, menu_path, pixmap_val) =
        if let Some(mut map) = all_props {
            let get_str = |map: &HashMap<String, OwnedValue>, k: &str| -> String {
                map.get(k)
                    .and_then(|v| v.downcast_ref::<&str>().ok().map(ToOwned::to_owned))
                    .unwrap_or_default()
            };
            let title = get_str(&map, "Title");
            let id = get_str(&map, "Id");
            let icon_name = get_str(&map, "IconName");
            let icon_theme_path = get_str(&map, "IconThemePath");
            let status = {
                let s = get_str(&map, "Status");
                if s.is_empty() {
                    "Active".to_string()
                } else {
                    s
                }
            };
            let menu_path = map
                .remove("Menu")
                .and_then(|v| zbus::zvariant::OwnedObjectPath::try_from(v).ok())
                .and_then(|p| {
                    let s = p.as_str();
                    if s.is_empty() || s == "/" {
                        None
                    } else {
                        Some(s.to_string())
                    }
                });
            let pixmap_val = map.remove("IconPixmap");
            (
                title,
                id,
                icon_name,
                icon_theme_path,
                status,
                menu_path,
                pixmap_val,
            )
        } else {
            let (title, id, icon_name, icon_theme_path, status, menu_path) = futures::join!(
                get_string_prop(&props, "Title"),
                get_string_prop(&props, "Id"),
                get_string_prop(&props, "IconName"),
                get_string_prop(&props, "IconThemePath"),
                get_string_prop(&props, "Status"),
                get_object_path_prop(&props, "Menu"),
            );
            if title.is_none()
                && id.is_none()
                && icon_name.is_none()
                && icon_theme_path.is_none()
                && status.is_none()
                && menu_path.is_none()
            {
                return None;
            }
            (
                title.unwrap_or_default(),
                id.unwrap_or_default(),
                icon_name.unwrap_or_default(),
                icon_theme_path.unwrap_or_default(),
                status.unwrap_or_else(|| "Active".to_string()),
                menu_path,
                None,
            )
        };

    let display_title = if !title.is_empty() { title } else { id };
    let icon_path = resolve_icon_path(&icon_name, &icon_theme_path);
    let icon_pixmap = if icon_path.is_none() {
        if let Some(val) = pixmap_val {
            decode_icon_pixmap(val)
        } else {
            get_icon_pixmap(&props).await
        }
    } else {
        None
    };

    Some(TrayItem {
        key: key.to_string(),
        bus_name,
        object_path,
        menu_path,
        title: display_title,
        icon_name,
        icon_path,
        icon_pixmap,
        status,
    })
}

async fn get_object_path_prop(props: &Proxy<'_>, prop: &str) -> Option<String> {
    let val: OwnedValue = props.call("Get", &(ITEM_INTERFACE, prop)).await.ok()?;
    let path = zbus::zvariant::OwnedObjectPath::try_from(val).ok()?;
    let s = path.as_str();
    if s.is_empty() || s == "/" {
        None
    } else {
        Some(s.to_string())
    }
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
    decode_icon_pixmap(val)
}

fn decode_icon_pixmap(val: OwnedValue) -> Option<Arc<RenderImage>> {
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
    let centered = trim_and_center(img_buf);
    let frame = Frame::new(centered);
    Some(Arc::new(RenderImage::new([frame])))
}

/// Crops transparent margins around the visible artwork and re-centers it in a square canvas.
fn trim_and_center(img: RgbaImage) -> RgbaImage {
    let (w, h) = img.dimensions();
    let mut min_x = w;
    let mut min_y = h;
    let mut max_x = 0u32;
    let mut max_y = 0u32;
    let mut found = false;

    for y in 0..h {
        for x in 0..w {
            if img.get_pixel(x, y)[3] > 8 {
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x);
                max_y = max_y.max(y);
                found = true;
            }
        }
    }

    if !found {
        return img;
    }

    let crop_w = max_x - min_x + 1;
    let crop_h = max_y - min_y + 1;
    let side = crop_w.max(crop_h);
    let mut out = RgbaImage::new(side, side);
    let dst_x = (side - crop_w) / 2;
    let dst_y = (side - crop_h) / 2;

    for y in 0..crop_h {
        for x in 0..crop_w {
            let p = *img.get_pixel(min_x + x, min_y + y);
            out.put_pixel(dst_x + x, dst_y + y, p);
        }
    }

    out
}

pub(crate) fn resolve_icon_path(icon_name: &str, theme_path: &str) -> Option<PathBuf> {
    if icon_name.is_empty() {
        return None;
    }

    static ICON_CACHE: std::sync::OnceLock<
        std::sync::Mutex<std::collections::HashMap<(String, String), Option<PathBuf>>>,
    > = std::sync::OnceLock::new();
    let cache = ICON_CACHE.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()));
    let cache_key = (icon_name.to_string(), theme_path.to_string());
    if let Ok(guard) = cache.lock() {
        if let Some(hit) = guard.get(&cache_key) {
            return hit.clone();
        }
    }

    let resolved = resolve_icon_path_uncached(icon_name, theme_path);
    if let Ok(mut guard) = cache.lock() {
        guard.insert(cache_key, resolved.clone());
    }
    resolved
}

fn resolve_icon_path_uncached(icon_name: &str, theme_path: &str) -> Option<PathBuf> {

    let direct = Path::new(icon_name);
    if direct.is_absolute() && direct.is_file() {
        return Some(direct.to_path_buf());
    }

    let mut search_dirs: Vec<PathBuf> = Vec::new();
    if !theme_path.is_empty() {
        search_dirs.push(PathBuf::from(theme_path));
    }
    if let Ok(home) = std::env::var("HOME") {
        let local_icons = PathBuf::from(&home).join(".local/share/icons");
        search_dirs.push(local_icons.join("hicolor"));
        search_dirs.push(local_icons.clone());
        if let Ok(entries) = std::fs::read_dir(&local_icons) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.is_dir() && p.file_name().and_then(|n| n.to_str()) != Some("hicolor") {
                    search_dirs.push(p);
                }
            }
        }
        search_dirs.push(PathBuf::from(&home).join(".local/share/flatpak/exports/share/icons/hicolor"));
        search_dirs.push(PathBuf::from(&home).join(".icons"));
    }
    search_dirs.push(PathBuf::from("/usr/share/icons/hicolor"));
    if let Ok(entries) = std::fs::read_dir("/usr/share/icons") {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
                if name != "hicolor" && name != "default" {
                    search_dirs.push(p);
                }
            }
        }
    }
    search_dirs.push(PathBuf::from("/var/lib/flatpak/exports/share/icons/hicolor"));
    search_dirs.push(PathBuf::from("/usr/share/icons"));
    search_dirs.push(PathBuf::from("/usr/share/pixmaps"));

    let exts = ["svg", "png", "xpm"];
    let sizes = [
        "scalable", "48x48", "32x32", "64x64", "24x24", "22x22", "128x128", "256x256", "512x512",
        "96x96", "16x16", "",
    ];
    let cats = [
        "apps",
        "status",
        "actions",
        "devices",
        "categories",
        "places",
        "mimetypes",
        "",
    ];

    for dir in &search_dirs {
        let exact_candidate = dir.join(icon_name);
        if exact_candidate.is_file() {
            return Some(exact_candidate);
        }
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
