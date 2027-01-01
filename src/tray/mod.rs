mod dbus;
mod icons;
mod watcher;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread;

use anyhow::Result;
use gpui::RenderImage;
use tokio::sync::mpsc;

pub(crate) use icons::resolve_icon_path;

pub(crate) const WATCHER_SERVICE: &str = "org.kde.StatusNotifierWatcher";
pub(crate) const WATCHER_PATH: &str = "/StatusNotifierWatcher";
pub(crate) const ITEM_INTERFACE: &str = "org.kde.StatusNotifierItem";
pub(crate) const DBUSMENU_INTERFACE: &str = "com.canonical.dbusmenu";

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
                if let Err(err) =
                    rt.block_on(watcher::run_tray_loop(items_clone, subs_clone, action_rx))
                {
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
