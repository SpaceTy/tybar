use std::time::{Duration, Instant};

use gpui::Context;

use crate::ui::popup::ProgressAnimator;
use crate::wifi::{AccessPoint, WifiService};

use super::WifiWidget;

impl WifiWidget {
    pub(super) fn refresh_networks(&mut self, cx: &mut Context<Self>) {
        self.refresh_gen = self.refresh_gen.wrapping_add(1);
        let gen = self.refresh_gen;
        let expected_enabled = self.enabled;
        self.refreshing = true;
        cx.notify();

        cx.spawn(async move |this, cx| {
            let (networks, actual_enabled) = cx
                .background_executor()
                .spawn(async move {
                    if !expected_enabled {
                        return (Vec::new(), false);
                    }
                    let service = WifiService::new();
                    if !service.is_enabled() {
                        (Vec::new(), false)
                    } else {
                        (service.rescan_networks(), true)
                    }
                })
                .await;

            let _ = this.update(cx, |this, cx| {
                if this.refresh_gen != gen {
                    return;
                }
                if this.networks != networks {
                    this.networks = networks;
                    this.main_width = 0.;
                    this.cached_target_size = None;
                }
                this.enabled = actual_enabled;
                this.last_updated = Instant::now();
                this.last_elapsed_label = "0".to_string();
                this.refreshing = false;
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn toggle_power(&mut self, cx: &mut Context<Self>) {
        let enabled = !self.enabled;
        self.enabled = enabled;
        self.expanded = None;
        self.shown_ssid = None;
        self.reveal = ProgressAnimator::default();
        self.main_width = 0.;
        self.cached_target_size = None;
        self.refresh_gen = self.refresh_gen.wrapping_add(1);
        self.refreshing = false;
        if !enabled && !self.networks.is_empty() {
            self.networks.clear();
            self.cached_target_size = None;
        }
        cx.notify();

        let gen = self.refresh_gen;
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { WifiService::new().set_enabled(enabled) })
                .await;
            if let Err(error) = result {
                eprintln!("Failed to change Wi-Fi power: {error:#}");
            }
            if !enabled {
                return;
            }
            for delay_ms in [150u64, 600, 1200] {
                cx.background_executor()
                    .timer(Duration::from_millis(delay_ms))
                    .await;
                let networks = cx
                    .background_executor()
                    .spawn(async move { WifiService::new().get_networks() })
                    .await;
                let done = this
                    .update(cx, |this, cx| {
                        if this.refresh_gen != gen || !this.enabled {
                            return true;
                        }
                        if !networks.is_empty() {
                            if this.networks != networks {
                                this.networks = networks;
                                this.main_width = 0.;
                                this.cached_target_size = None;
                            }
                            cx.notify();
                            return true;
                        }
                        false
                    })
                    .unwrap_or(true);
                if done {
                    break;
                }
            }
            let _ = this.update(cx, |this, cx| {
                if this.refresh_gen == gen && this.enabled {
                    this.refresh_networks(cx);
                }
            });
        })
        .detach();
    }

    pub(super) fn set_network_connected(&mut self, ssid: String, connect: bool, cx: &mut Context<Self>) {
        self.refresh_gen = self.refresh_gen.wrapping_add(1);
        let gen = self.refresh_gen;
        self.refreshing = false;

        for network in &mut self.networks {
            if network.ssid == ssid {
                network.connected = connect;
            } else if connect {
                network.connected = false;
            }
        }
        self.networks.sort_by(|a, b| {
            b.connected
                .cmp(&a.connected)
                .then_with(|| b.signal.cmp(&a.signal))
                .then_with(|| a.ssid.cmp(&b.ssid))
        });
        cx.notify();

        cx.spawn(async move |this, cx| {
            let (result, networks, actual_enabled) = cx
                .background_executor()
                .spawn(async move {
                    let service = WifiService::new();
                    let result = if connect {
                        service.connect(&ssid)
                    } else {
                        service.disconnect(&ssid)
                    };
                    let enabled = service.is_enabled();
                    let networks = if enabled { service.get_networks() } else { Vec::new() };
                    (result, networks, enabled)
                })
                .await;
            if let Err(error) = result {
                eprintln!("Failed to change Wi-Fi connection: {error:#}");
            }
            let _ = this.update(cx, |this, cx| {
                if this.refresh_gen != gen {
                    return;
                }
                if this.networks != networks {
                    this.networks = networks;
                    this.main_width = 0.;
                    this.cached_target_size = None;
                }
                this.enabled = actual_enabled;
                this.last_updated = Instant::now();
                this.last_elapsed_label = "0".to_string();
                this.refreshing = false;
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn toggle_block(&mut self, ssid: String, ap: AccessPoint, cx: &mut Context<Self>) {
        if self.applying {
            return;
        }
        self.applying = true;
        self.failed = false;
        self.popup.set_close_on_unfocus(false);
        cx.notify();
        let service = self.wifi_service.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { service.lock().unwrap().toggle_block(&ssid, &ap).map(|_| ap) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.popup.set_close_on_unfocus(true);
                this.applying = false;
                this.failed = result.is_err();
                match result {
                    Ok(changed) => {
                        for ap in this.networks.iter_mut().flat_map(|n| &mut n.aps) {
                            if ap.device == changed.device && ap.bssid == changed.bssid {
                                ap.blocked = !changed.blocked;
                            }
                        }
                        this.main_width = 0.;
                        this.cached_target_size = None;
                    }
                    Err(error) => eprintln!("Wi-Fi block failed: {error:#}"),
                }
                this.refresh_networks(cx);
            });
        })
        .detach();
    }
}
