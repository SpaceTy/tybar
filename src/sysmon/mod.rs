mod nm;

use std::collections::HashMap;
use std::ffi::CString;
use std::thread;
use std::time::Duration;

use futures::StreamExt;
use zbus::zvariant::OwnedValue;
use zbus::{Connection, MatchRule, MessageStream, Proxy};

use nm::query_nm_state;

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

/// Returns `(used_bytes, total_bytes, used_pct)` for the root filesystem via `statvfs`.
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

    let (mut last_net, mut active_ap_path) = query_nm_state(&conn).await;
    let _ = tx.unbounded_send(SystemBusEvent::Network {
        name: last_net.0.clone(),
        connected: last_net.1,
        signal: last_net.2,
    });

    let adapter_path = bt_adapter_path.unwrap_or_else(|| "/org/bluez/hci0".to_string());
    let mut last_bt = query_bt_powered(&conn, &adapter_path).await;
    if last_bt.is_some() {
        let _ = tx.unbounded_send(SystemBusEvent::BluetoothChanged);
    }

    let nm_rule = MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .sender("org.freedesktop.NetworkManager")?
        .interface("org.freedesktop.DBus.Properties")?
        .member("PropertiesChanged")?
        .build();
    let mut nm_stream = MessageStream::for_match_rule(nm_rule, &conn, Some(64)).await?;

    let bt_rule = MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .sender("org.bluez")?
        .interface("org.freedesktop.DBus.Properties")?
        .member("PropertiesChanged")?
        .arg(0, "org.bluez.Adapter1")?
        .build();
    let mut bt_stream = MessageStream::for_match_rule(bt_rule, &conn, Some(16)).await?;

    let bt_device_rule = MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .sender("org.bluez")?
        .interface("org.freedesktop.DBus.Properties")?
        .member("PropertiesChanged")?
        .arg(0, "org.bluez.Device1")?
        .build();
    let mut bt_device_stream =
        MessageStream::for_match_rule(bt_device_rule, &conn, Some(32)).await?;

    let mut nm_refresh_pending = false;
    let debounce = tokio::time::sleep(Duration::from_secs(3600));
    tokio::pin!(debounce);

    loop {
        tokio::select! {
            maybe_msg = nm_stream.next() => {
                let Some(Ok(msg)) = maybe_msg else { break };
                let Ok((iface, changed, _)) = msg
                    .body()
                    .deserialize::<(String, HashMap<String, OwnedValue>, Vec<String>)>()
                else {
                    continue;
                };
                if iface == "org.freedesktop.NetworkManager.AccessPoint" {
                    let header = msg.header();
                    let msg_path = header.path().map(|p| p.as_str());
                    if msg_path.is_some() && msg_path == active_ap_path.as_deref() {
                        if let Some(val) = changed.get("Strength") {
                            if let Ok(sig) = u8::try_from(
                                val.try_clone().unwrap_or_else(|_| OwnedValue::from(0u8))
                            ) {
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
                } else if nm::should_refresh_nm(&iface, &changed) && !nm_refresh_pending {
                    nm_refresh_pending = true;
                    debounce.as_mut().reset(tokio::time::Instant::now() + Duration::from_millis(80));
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
                let Some(Ok(msg)) = maybe_msg else { break };
                if let Ok((_, changed, _)) = msg
                    .body()
                    .deserialize::<(String, HashMap<String, OwnedValue>, Vec<String>)>()
                {
                    if let Some(val) = changed.get("Powered") {
                        if let Ok(powered) = bool::try_from(
                            val.try_clone().unwrap_or_else(|_| OwnedValue::from(false))
                        ) {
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
                let Some(Ok(msg)) = maybe_msg else { break };
                if let Ok((_, changed, _)) = msg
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
