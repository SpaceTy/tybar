use std::time::{Duration, Instant};

use bluer::Address;
use gpui::Context;

use super::BluetoothWidget;

impl BluetoothWidget {
    pub(super) fn refresh_devices(&mut self, cx: &mut Context<Self>) {
        if self.refreshing {
            return;
        }
        self.refreshing = true;
        cx.notify();

        let refresh_start = Instant::now();
        let service = self.bluetooth_service.clone();
        let update_power = self.bluetooth_enabled;

        cx.spawn(async move |this, cx| {
            let (devices, actual_powered) = cx
                .background_executor()
                .spawn(async move {
                    service
                        .lock()
                        .map(|s| (s.get_devices(), s.is_powered()))
                        .unwrap_or_else(|_| (Vec::new(), false))
                })
                .await;

            let elapsed = refresh_start.elapsed();
            if elapsed < Duration::from_millis(600) {
                cx.background_executor()
                    .timer(Duration::from_millis(600) - elapsed)
                    .await;
            }

            let _ = this.update(cx, |this, cx| {
                if this.devices != devices {
                    this.devices = devices;
                    this.size.invalidate();
                }
                this.last_updated = Instant::now();
                this.last_elapsed_label = "0".to_string();
                if update_power {
                    this.powered = actual_powered;
                }
                this.refreshing = false;
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn toggle_power(&mut self, cx: &mut Context<Self>) {
        let power = !self.powered;
        self.powered = power;
        cx.notify();

        if !self.bluetooth_enabled {
            return;
        }

        let service = self.bluetooth_service.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    match service.lock() {
                        Ok(s) if power => s.power_on(),
                        Ok(s) => s.power_off(),
                        Err(_) => Err(anyhow::anyhow!("Bluetooth service lock poisoned")),
                    }
                })
                .await;
            if let Err(error) = result {
                eprintln!("Failed to change Bluetooth power: {error:#}");
            }
            let _ = this.update(cx, |this, cx| this.refresh_devices(cx));
        })
        .detach();
    }

    pub(super) fn set_device_connected(
        &mut self,
        address: Address,
        connect: bool,
        cx: &mut Context<Self>,
    ) {
        if let Some(device) = self.devices.iter_mut().find(|d| d.address == address) {
            device.connected = connect;
        }
        cx.notify();

        if !self.bluetooth_enabled {
            return;
        }

        let service = self.bluetooth_service.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    match service.lock() {
                        Ok(s) if connect => s.connect_device(address),
                        Ok(s) => s.disconnect_device(address),
                        Err(_) => Err(anyhow::anyhow!("Bluetooth service lock poisoned")),
                    }
                })
                .await;
            if let Err(error) = result {
                eprintln!("Failed to change device connection: {error:#}");
            }
            let _ = this.update(cx, |this, cx| this.refresh_devices(cx));
        })
        .detach();
    }

    pub(super) fn pair_device(&mut self, address: Address, cx: &mut Context<Self>) {
        if !self.bluetooth_enabled {
            return;
        }

        let service = self.bluetooth_service.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    match service.lock() {
                        Ok(s) => s.pair_device(address),
                        Err(_) => Err(anyhow::anyhow!("Bluetooth service lock poisoned")),
                    }
                })
                .await;
            if let Err(error) = result {
                eprintln!("Failed to pair device: {error:#}");
            }
            let _ = this.update(cx, |this, cx| this.refresh_devices(cx));
        })
        .detach();
    }
}
