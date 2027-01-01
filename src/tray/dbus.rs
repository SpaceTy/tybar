use std::collections::HashMap;
use std::sync::Arc;

use gpui::RenderImage;
use zbus::zvariant::{ObjectPath, OwnedValue};
use zbus::{Connection, Proxy};

use super::icons::{decode_icon_pixmap, resolve_icon_path};
use super::watcher::split_item_key;
use super::{TrayAction, TrayItem, TrayMenu, TrayMenuItem, DBUSMENU_INTERFACE, ITEM_INTERFACE};

pub(super) async fn handle_action(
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
            let Some(item) = item_map.get(&key) else { return };
            let Some(menu_path) = &item.menu_path else { return };
            let Ok(path) = ObjectPath::try_from(menu_path.as_str()) else { return };
            let Ok(proxy) =
                Proxy::new(conn, item.bus_name.as_str(), path, DBUSMENU_INTERFACE).await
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
    let Some(item) = item_map.get(key) else { return };
    let Ok(path) = ObjectPath::try_from(item.object_path.as_str()) else { return };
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
    Some(parse_menu_node_raw(root)?.children)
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

    let checked = (!toggle_type.is_empty() && toggle_state >= 0).then_some(toggle_state == 1);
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

pub(super) async fn fetch_tray_item(conn: &Connection, key: &str) -> Option<TrayItem> {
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
            let status = match get_str(&map, "Status") {
                s if s.is_empty() => "Active".to_string(),
                s => s,
            };
            let menu_path = map
                .remove("Menu")
                .and_then(|v| zbus::zvariant::OwnedObjectPath::try_from(v).ok())
                .and_then(|p| {
                    let s = p.as_str();
                    (!s.is_empty() && s != "/").then(|| s.to_string())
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
    (!s.is_empty() && s != "/").then(|| s.to_string())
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
