use bluer::{Adapter, Address, Session};
use tokio::runtime::Runtime;
use anyhow::Result;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BluetoothDevice {
    pub address: Address,
    pub name: String,
    pub icon: String,
    pub connected: bool,
    pub paired: bool,
}

impl BluetoothDevice {
    pub fn get_icon_name(&self) -> &'static str {
        match self.icon.as_str() {
            "audio-card" | "audio-headset" => "audio-headphones",
            "input-keyboard" => "input-keyboard",
            "input-mouse" => "input-mouse",
            "input-tablet" => "input-tablet",
            "phone" => "phone",
            "computer" => "computer",
            "camera-photo" => "camera-photo",
            "camera-video" => "camera-video",
            _ => "bluetooth",
        }
    }
}

pub struct BluetoothService {
    rt: Runtime,
    #[allow(dead_code)] // Kept to maintain session lifetime
    session: Session,
    adapter: Adapter,
}

impl BluetoothService {
    pub fn new() -> Result<Self> {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        let (session, adapter) = rt.block_on(async {
            let session = Session::new().await?;
            let adapter = session.default_adapter().await?;
            adapter.set_powered(true).await?;
            Ok::<(Session, Adapter), anyhow::Error>((session, adapter))
        })?;

        Ok(Self {
            rt,
            session,
            adapter,
        })
    }

    pub fn adapter_object_path(&self) -> String {
        format!("/org/bluez/{}", self.adapter.name())
    }

    pub fn is_powered(&self) -> bool {
        self.rt.block_on(async {
            self.adapter.is_powered().await.unwrap_or(false)
        })
    }

    pub fn power_on(&self) -> Result<()> {
        self.rt.block_on(async {
            self.adapter.set_powered(true).await?;
            Ok(())
        })
    }

    pub fn power_off(&self) -> Result<()> {
        self.rt.block_on(async {
            self.adapter.set_powered(false).await?;
            Ok(())
        })
    }

    pub fn get_devices(&self) -> Vec<BluetoothDevice> {
        self.rt.block_on(async {
            let Ok(device_addresses) = self.adapter.device_addresses().await else {
                return Vec::new();
            };

            let futs = device_addresses.into_iter().filter_map(|addr| {
                let device = self.adapter.device(addr).ok()?;
                Some(async move {
                    let (name, icon, connected, paired) = futures::join!(
                        device.name(),
                        device.icon(),
                        device.is_connected(),
                        device.is_paired(),
                    );
                    BluetoothDevice {
                        address: addr,
                        name: name
                            .ok()
                            .flatten()
                            .unwrap_or_else(|| "Unknown Device".to_string()),
                        icon: icon
                            .ok()
                            .flatten()
                            .unwrap_or_else(|| "bluetooth".to_string()),
                        connected: connected.unwrap_or(false),
                        paired: paired.unwrap_or(false),
                    }
                })
            });

            let mut devices: Vec<BluetoothDevice> = futures::future::join_all(futs).await;

            // Sort devices: specific device first, then connected, then paired, then name
            devices.sort_by(|a, b| {
                let a_special = a.name == "WF-C700";
                let b_special = b.name == "WF-C700";

                if a_special != b_special {
                    return b_special.cmp(&a_special);
                }

                if a.connected != b.connected {
                    return b.connected.cmp(&a.connected);
                }

                if a.paired != b.paired {
                    return b.paired.cmp(&a.paired);
                }

                a.name.cmp(&b.name)
            });

            devices
        })
    }

    pub fn connect_device(&self, address: Address) -> Result<()> {
        self.rt.block_on(async {
            let device = self.adapter.device(address)?;
            if !device.is_connected().await? {
                device.connect().await?;
            }
            Ok(())
        })
    }

    pub fn disconnect_device(&self, address: Address) -> Result<()> {
        self.rt.block_on(async {
            let device = self.adapter.device(address)?;
            if device.is_connected().await? {
                device.disconnect().await?;
            }
            Ok(())
        })
    }

    pub fn pair_device(&self, address: Address) -> Result<()> {
        self.rt.block_on(async {
            let device = self.adapter.device(address)?;
            if !device.is_paired().await? {
                device.pair().await?;
            }
            Ok(())
        })
    }
}