use std::collections::HashMap;

use zbus::zvariant::{OwnedObjectPath, OwnedValue};
use zbus::{Connection, Proxy};

pub(super) fn should_refresh_nm(iface: &str, changed: &HashMap<String, OwnedValue>) -> bool {
    (iface == "org.freedesktop.NetworkManager"
        && (changed.contains_key("ActiveConnections")
            || changed.contains_key("PrimaryConnection")
            || changed.contains_key("State")
            || changed.contains_key("WirelessEnabled")))
        || (iface == "org.freedesktop.NetworkManager.Device.Wireless"
            && changed.contains_key("ActiveAccessPoint"))
        || (iface == "org.freedesktop.NetworkManager.Connection.Active"
            && (changed.contains_key("State") || changed.contains_key("SpecificObject")))
}

pub(super) async fn query_nm_state(
    conn: &Connection,
) -> ((String, bool, Option<u32>), Option<String>) {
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
            let ap_path_str = resolve_active_ap(conn, &active).await;
            let signal = if let Some(ref ap_path) = ap_path_str {
                query_ap_strength(conn, ap_path).await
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

async fn resolve_active_ap(conn: &Connection, active: &Proxy<'_>) -> Option<String> {
    if let Ok(spec) = active.get_property::<OwnedObjectPath>("SpecificObject").await {
        if spec.as_str() != "/" && !spec.as_str().is_empty() {
            return Some(spec.as_str().to_string());
        }
    }
    let devs = active
        .get_property::<Vec<OwnedObjectPath>>("Devices")
        .await
        .ok()?;
    let dev_path = devs.first()?;
    let wdev = Proxy::new(
        conn,
        "org.freedesktop.NetworkManager",
        dev_path.as_str(),
        "org.freedesktop.NetworkManager.Device.Wireless",
    )
    .await
    .ok()?;
    let ap = wdev
        .get_property::<OwnedObjectPath>("ActiveAccessPoint")
        .await
        .ok()?;
    if ap.as_str() != "/" && !ap.as_str().is_empty() {
        Some(ap.as_str().to_string())
    } else {
        None
    }
}

async fn query_ap_strength(conn: &Connection, ap_path: &str) -> Option<u32> {
    let ap_proxy = Proxy::new(
        conn,
        "org.freedesktop.NetworkManager",
        ap_path,
        "org.freedesktop.NetworkManager.AccessPoint",
    )
    .await
    .ok()?;
    ap_proxy
        .get_property::<u8>("Strength")
        .await
        .ok()
        .map(u32::from)
}
