use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures::StreamExt;
use gpui::Context;

use crate::bluetooth::BluetoothService;

use super::system::{bluetooth_status_label, read_volume};
use super::TopBar;

impl TopBar {
    pub(super) fn spawn_prewarms(&self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let items = cx
                .background_executor()
                .spawn(async move {
                    crate::clipboard::query_clipboard("", crate::clipboard::DEFAULT_CLIPBOARD_LIMIT)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.clipboard_items.is_empty() {
                    this.clipboard_items = items;
                }
                if this.clipboard_window.is_none() && this.clipboard_pending_toggle.is_none() {
                    this.create_clipboard(true, 24.0, cx);
                }
            });
        })
        .detach();

        let initial_apps = cx.background_executor().spawn(async {
            crate::launcher::load_applications()
                .into_iter()
                .map(Arc::new)
                .collect()
        });
        cx.spawn(async move |this, cx| {
            let apps = initial_apps.await;
            let _ = this.update(cx, |this, cx| {
                if this.launcher_apps.is_empty() {
                    this.launcher_apps = apps;
                }
                if this.launcher_window.is_none() && this.launcher_pending_toggle.is_none() {
                    this.create_launcher(true, cx);
                }
            });
        })
        .detach();
    }

    pub(super) fn spawn_event_monitors(
        &self,
        bt_adapter_path: Option<String>,
        bt_status_service: Arc<Mutex<BluetoothService>>,
        cx: &mut Context<Self>,
    ) {
        let mut sys_rx = crate::sysmon::spawn_system_bus_monitor(bt_adapter_path);
        cx.spawn(async move |this, cx| {
            while let Some(event) = sys_rx.next().await {
                match event {
                    crate::sysmon::SystemBusEvent::Network {
                        name,
                        connected,
                        signal,
                    } => {
                        let ok = this
                            .update(cx, |this, cx| {
                                if this.state.network != name
                                    || this.state.network_connected != connected
                                    || this.state.network_signal != signal
                                {
                                    this.state.network = name;
                                    this.state.network_connected = connected;
                                    this.state.network_signal = signal;
                                    cx.notify();
                                }
                            })
                            .is_ok();
                        if !ok {
                            break;
                        }
                    }
                    crate::sysmon::SystemBusEvent::BluetoothChanged => {
                        let service = bt_status_service.clone();
                        let (powered, devices) = cx
                            .background_executor()
                            .spawn(async move {
                                service
                                    .lock()
                                    .map(|s| (s.is_powered(), s.get_devices()))
                                    .unwrap_or((false, Vec::new()))
                            })
                            .await;
                        let next = bluetooth_status_label(powered, &devices);
                        let ok = this
                            .update(cx, |this, cx| {
                                if this.state.bt_status != next {
                                    this.state.bt_status = next;
                                    cx.notify();
                                }
                            })
                            .is_ok();
                        if !ok {
                            break;
                        }
                    }
                }
            }
        })
        .detach();

        if let Some(tray) = &self.tray_service {
            let mut tray_rx = tray.subscribe_items();
            cx.spawn(async move |this, cx| {
                while let Some(items) = tray_rx.next().await {
                    let ok = this
                        .update(cx, |this, cx| {
                            this.state.tray_items = items;
                            cx.notify();
                        })
                        .is_ok();
                    if !ok {
                        break;
                    }
                }
            })
            .detach();
        }

        let (tx, mut rx) = futures::channel::mpsc::unbounded::<(u32, bool)>();
        let _ = std::thread::Builder::new()
            .name("tybar-audio".to_string())
            .spawn(move || {
                let mut last_vol = read_volume();
                if tx.unbounded_send(last_vol).is_err() {
                    return;
                }
                let Ok(mut child) = Command::new("pactl")
                    .arg("subscribe")
                    .stdin(Stdio::null())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::null())
                    .spawn()
                else {
                    return;
                };
                let Some(stdout) = child.stdout.take() else { return };
                for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                    if line.contains("on sink ") || line.contains("on server") {
                        let vol = read_volume();
                        if vol != last_vol {
                            last_vol = vol;
                            if tx.unbounded_send(vol).is_err() {
                                break;
                            }
                        }
                    }
                }
                let _ = child.kill();
            });
        cx.spawn(async move |this, cx| {
            while let Some((vol, muted)) = rx.next().await {
                let ok = this
                    .update(cx, |this, cx| {
                        if this.state.volume_pct != vol || this.state.volume_muted != muted {
                            this.state.volume_pct = vol;
                            this.state.volume_muted = muted;
                            cx.notify();
                        }
                    })
                    .is_ok();
                if !ok {
                    break;
                }
            }
        })
        .detach();

        let dir = crate::ui::quickfiles::downloads_directory(&self.config.quickfiles);
        let (tx, mut rx) = futures::channel::mpsc::unbounded::<Vec<PathBuf>>();
        let _ = std::thread::Builder::new()
            .name("tybar-downloads".to_string())
            .spawn(move || {
                let mut known =
                    crate::ui::quickfiles::snapshot_downloads(&dir).unwrap_or_default();
                loop {
                    std::thread::sleep(Duration::from_millis(500));
                    let Ok(current) = crate::ui::quickfiles::snapshot_downloads(&dir) else {
                        continue;
                    };
                    let new_files: Vec<PathBuf> = current.difference(&known).cloned().collect();
                    known = current;
                    if !new_files.is_empty() && tx.unbounded_send(new_files).is_err() {
                        break;
                    }
                }
            });
        cx.spawn(async move |this, cx| {
            while let Some(paths) = rx.next().await {
                let ok = this
                    .update(cx, |this, cx| {
                        if let Ok(mut new_downloads) = this.new_downloads.lock() {
                            for path in paths {
                                new_downloads.insert(path);
                            }
                        }
                        this.quickfiles_shake_gen = this.quickfiles_shake_gen.wrapping_add(1);
                        cx.notify();
                    })
                    .is_ok();
                if !ok {
                    break;
                }
            }
        })
        .detach();
    }
}
