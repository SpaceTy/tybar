use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use anyhow::Result;
use futures::StreamExt;
use tokio::sync::mpsc;
use zbus::{interface, Proxy};

use super::dbus::{fetch_tray_item, handle_action};
use super::{TrayAction, TrayItem, WATCHER_PATH, WATCHER_SERVICE};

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

pub(super) fn normalize_item_key(service: &str, sender: Option<&str>) -> String {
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

pub(super) fn split_item_key(key: &str) -> (String, String) {
    if let Some((bus, path)) = key.split_once('/') {
        (bus.to_string(), format!("/{path}"))
    } else {
        (key.to_string(), "/StatusNotifierItem".to_string())
    }
}

pub(super) async fn run_tray_loop(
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
