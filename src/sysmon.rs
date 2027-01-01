use std::collections::HashMap;
use std::ffi::CString;
use std::thread;
use std::time::Duration;

use futures::StreamExt;
use zbus::zvariant::{OwnedObjectPath, OwnedValue};
use zbus::{Connection, MatchRule, MessageStream, Proxy};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SystemBusEvent {
    Network {
        name: String,
        connected: bool,
        signal: Option<u32>,
    },
    BluetoothChanged,
}

pub fn read_local_clock() -> String {
    jiff::Zoned::now().strftime("%H:%M %a %d").to_string()
}

pub fn read_world_clock(tz: &str) -> (String, String) {
    if let Ok(zoned) = jiff::Timestamp::now().in_tz(tz) {
        let time = zoned.strftime("%H:%M").to_string();
        let meta = zoned.strftime("%a %d · %Z").to_string();
        return (time, meta);
    }
    ("--:--".to_string(), tz.to_string())
}

/// Returns `(used_bytes, total_bytes, used_pct)` for the root filesystem via `statvfs` (zero subprocesses).
pub fn read_root_disk_stats() -> (u64, u64, u32) {
    let Ok(path) = CString::new("/") else {
        return (0, 0, 0);
    };
    let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };
    let rc = unsafe { libc::statvfs(path.as_ptr(), &mut stat) };
    if rc != 0 {
        return (0, 0, 0);
    }
    let frsize = if stat.f_frsize > 0 {
        stat.f_frsize as u64
    } else {
        stat.f_bsize as u64
    };
    let total = (stat.f_blocks as u64).saturating_mul(frsize);
    let free = (stat.f_bfree as u64).saturating_mul(frsize);
    let avail = (stat.f_bavail as u64).saturating_mul(frsize);
    let used = total.saturating_sub(free);
    // Match `df` percentage calculation: used / (used + avail)
    let df_denom = used.saturating_add(avail);
    let pct = if df_denom == 0 {
        0
    } else {
        ((used as f64 / df_denom as f64) * 100.0).ceil().min(100.0) as u32
    };
    (used, total, pct)
}

pub fn spawn_system_bus_monitor(
    bt_adapter_path: Option<String>,
) -> futures::channel::mpsc::UnboundedReceiver<SystemBusEvent> {
    let (tx, rx) = futures::channel::mpsc::unbounded();
    let _ = thread::Builder::new()
        .name("tybar-sysbus".to_string())
        .spawn(move || {
            let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            else {
                return;
            };
            let _ = rt.block_on(run_system_bus_loop(bt_adapter_path, tx));
        });
    rx
}

async fn run_system_bus_loop(
    bt_adapter_path: Option<String>,
    tx: futures::channel::mpsc::UnboundedSender<SystemBusEvent>,
) -> anyhow::Result<()> {
    let conn = Connection::system().await?;

    // Initial NetworkManager snapshot
    let (mut last_net, mut active_ap_path) = query_nm_state(&conn).await;
    let _ = tx.unbounded_send(SystemBusEvent::Network {
        name: last_net.0.clone(),
        connected: last_net.1,
        signal: last_net.2,
    });

    // Initial BlueZ adapter power snapshot
    let adapter_path = bt_adapter_path.unwrap_or_else(|| "/org/bluez/hci0".to_string());
    let mut last_bt = query_bt_powered(&conn, &adapter_path).await;
    if last_bt.is_some() {
        let _ = tx.unbounded_send(SystemBusEvent::BluetoothChanged);
    }

    // Subscribe to NetworkManager PropertiesChanged (connection changes + AP strength changes)
    let nm_rule = MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .sender("org.freedesktop.NetworkManager")?
        .interface("org.freedesktop.DBus.Properties")?
        .member("PropertiesChanged")?
        .build();
    let mut nm_stream = MessageStream::for_match_rule(nm_rule, &conn, Some(64)).await?;

    // Subscribe to BlueZ Adapter1 PropertiesChanged
    let bt_rule = MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .sender("org.bluez")?
        .interface("org.freedesktop.DBus.Properties")?
        .member("PropertiesChanged")?
        .arg(0, "org.bluez.Adapter1")?
        .build();
    let mut bt_stream = MessageStream::for_match_rule(bt_rule, &conn, Some(16)).await?;

    // Subscribe to BlueZ Device1 PropertiesChanged (connection, name, etc.)
    let bt_device_rule = MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .sender("org.bluez")?
        .interface("org.freedesktop.DBus.Properties")?
        .member("PropertiesChanged")?
        .arg(0, "org.bluez.Device1")?
        .build();
    let mut bt_device_stream = MessageStream::for_match_rule(bt_device_rule, &conn, Some(32)).await?;

    let mut nm_refresh_pending = false;
    let debounce = tokio::time::sleep(Duration::from_secs(3600));
    tokio::pin!(debounce);

    loop {
        tokio::select! {
            maybe_msg = nm_stream.next() => {
                let Some(Ok(msg)) = maybe_msg else {
                    break;
                };
                let Ok((iface, changed, _invalidated)) = msg
                    .body()
                    .deserialize::<(String, HashMap<String, OwnedValue>, Vec<String>)>()
                else {
                    continue;
                };

                if iface == "org.freedesktop.NetworkManager.AccessPoint" {
                    // Only care about the currently active AP's signal strength.
                    let header = msg.header();
                    let msg_path = header.path().map(|p| p.as_str());
                    if msg_path.is_some() && msg_path == active_ap_path.as_deref() {
                        if let Some(val) = changed.get("Strength") {
                            if let Ok(sig) = u8::try_from(val.try_clone().unwrap_or_else(|_| OwnedValue::from(0u8))) {
                                let new_sig = Some(sig as u32);
                                if last_net.1 && last_net.2 != new_sig {
                                    last_net.2 = new_sig;
                                    if tx.unbounded_send(SystemBusEvent::Network {
                                        name: last_net.0.clone(),
                                        connected: last_net.1,
                                        signal: last_net.2,
                                    }).is_err() {
                                        break;
                                    }
                                }
                            }
                        }
                    }
                } else if iface == "org.freedesktop.NetworkManager"
                    && (changed.contains_key("ActiveConnections")
                        || changed.contains_key("PrimaryConnection")
                        || changed.contains_key("State")
                        || changed.contains_key("WirelessEnabled"))
                    || iface == "org.freedesktop.NetworkManager.Device.Wireless"
                        && changed.contains_key("ActiveAccessPoint")
                    || iface == "org.freedesktop.NetworkManager.Connection.Active"
                        && (changed.contains_key("State") || changed.contains_key("SpecificObject"))
                {
                    if !nm_refresh_pending {
                        nm_refresh_pending = true;
                        debounce.as_mut().reset(tokio::time::Instant::now() + Duration::from_millis(80));
                    }
                }
            }
            () = &mut debounce, if nm_refresh_pending => {
                nm_refresh_pending = false;
                let (next_net, next_ap) = query_nm_state(&conn).await;
                active_ap_path = next_ap;
                if next_net != last_net {
                    last_net = next_net;
                    if tx.unbounded_send(SystemBusEvent::Network {
                        name: last_net.0.clone(),
                        connected: last_net.1,
                        signal: last_net.2,
                    }).is_err() {
                        break;
                    }
                }
            }
            maybe_msg = bt_stream.next() => {
                let Some(Ok(msg)) = maybe_msg else {
                    break;
                };
                if let Ok((_iface, changed, _invalidated)) = msg
                    .body()
                    .deserialize::<(String, HashMap<String, OwnedValue>, Vec<String>)>()
                {
                    if let Some(val) = changed.get("Powered") {
                        if let Ok(powered) = bool::try_from(val.try_clone().unwrap_or_else(|_| OwnedValue::from(false))) {
                            if last_bt != Some(powered) {
                                last_bt = Some(powered);
                                if tx.unbounded_send(SystemBusEvent::BluetoothChanged).is_err() {
                                    break;
                                }
                            }
                        }
                    }
                }
            }
            maybe_msg = bt_device_stream.next() => {
                let Some(Ok(msg)) = maybe_msg else {
                    break;
                };
                if let Ok((_iface, changed, _invalidated)) = msg
                    .body()
                    .deserialize::<(String, HashMap<String, OwnedValue>, Vec<String>)>()
                {
                    if changed.contains_key("Connected")
                        || changed.contains_key("Name")
                        || changed.contains_key("Alias")
                    {
                        if tx.unbounded_send(SystemBusEvent::BluetoothChanged).is_err() {
                            break;
                        }
                    }
                }
            }
        }
    }

    Ok(())
}

async fn query_bt_powered(conn: &Connection, adapter_path: &str) -> Option<bool> {
    let proxy = Proxy::new(conn, "org.bluez", adapter_path, "org.bluez.Adapter1")
        .await
        .ok()?;
    proxy.get_property::<bool>("Powered").await.ok()
}

async fn query_nm_state(conn: &Connection) -> ((String, bool, Option<u32>), Option<String>) {
    let Ok(nm) = Proxy::new(
        conn,
        "org.freedesktop.NetworkManager",
        "/org/freedesktop/NetworkManager",
        "org.freedesktop.NetworkManager",
    )
    .await
    else {
        return (("Disconnected".to_string(), false, None), None);
    };

    let Ok(active_conns) = nm
        .get_property::<Vec<OwnedObjectPath>>("ActiveConnections")
        .await
    else {
        return (("Disconnected".to_string(), false, None), None);
    };

    let mut fallback_eth: Option<String> = None;

    for conn_path in active_conns {
        let Ok(active) = Proxy::new(
            conn,
            "org.freedesktop.NetworkManager",
            conn_path.as_str(),
            "org.freedesktop.NetworkManager.Connection.Active",
        )
        .await
        else {
            continue;
        };

        // State == 2 means NM_ACTIVE_CONNECTION_STATE_ACTIVATED
        let state = active.get_property::<u32>("State").await.unwrap_or(0);
        if state != 2 {
            continue;
        }
        let conn_type = active
            .get_property::<String>("Type")
            .await
            .unwrap_or_default();
        let conn_id = active
            .get_property::<String>("Id")
            .await
            .unwrap_or_default();

        if conn_type == "802-11-wireless" {
            let mut ap_path_str: Option<String> = None;
            if let Ok(spec) = active.get_property::<OwnedObjectPath>("SpecificObject").await {
                if spec.as_str() != "/" && !spec.as_str().is_empty() {
                    ap_path_str = Some(spec.as_str().to_string());
                }
            }
            // Fallback to wireless device's ActiveAccessPoint if SpecificObject is "/"
            if ap_path_str.is_none() {
                if let Ok(devs) = active
                    .get_property::<Vec<OwnedObjectPath>>("Devices")
                    .await
                {
                    if let Some(dev_path) = devs.first() {
                        if let Ok(wdev) = Proxy::new(
                            conn,
                            "org.freedesktop.NetworkManager",
                            dev_path.as_str(),
                            "org.freedesktop.NetworkManager.Device.Wireless",
                        )
                        .await
                        {
                            if let Ok(ap) = wdev
                                .get_property::<OwnedObjectPath>("ActiveAccessPoint")
                                .await
                            {
                                if ap.as_str() != "/" && !ap.as_str().is_empty() {
                                    ap_path_str = Some(ap.as_str().to_string());
                                }
                            }
                        }
                    }
                }
            }

            let signal = if let Some(ref ap_path) = ap_path_str {
                if let Ok(ap_proxy) = Proxy::new(
                    conn,
                    "org.freedesktop.NetworkManager",
                    ap_path.as_str(),
                    "org.freedesktop.NetworkManager.AccessPoint",
                )
                .await
                {
                    ap_proxy
                        .get_property::<u8>("Strength")
                        .await
                        .ok()
                        .map(|s| s as u32)
                } else {
                    None
                }
            } else {
                None
            };

            return ((conn_id, true, signal), ap_path_str);
        } else if conn_type == "802-3-ethernet" && fallback_eth.is_none() {
            fallback_eth = Some(conn_id);
        }
    }

    if let Some(eth_name) = fallback_eth {
        return ((eth_name, true, None), None);
    }

    (("Disconnected".to_string(), false, None), None)
}
