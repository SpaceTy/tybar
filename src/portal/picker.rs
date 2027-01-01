use std::collections::HashMap;
use std::sync::Mutex;

use futures::channel::mpsc;
use tokio::sync::oneshot;
use zbus::zvariant::{ObjectPath, OwnedValue, Value};

use super::app_chooser::AppPickRequest;
use super::DESKTOP;

type PortalReply = (u32, HashMap<String, OwnedValue>);

pub(super) struct ScreenshotPortal;

fn color_response(bytes: &[u8]) -> PortalReply {
    #[derive(serde::Deserialize)]
    struct Pick {
        rgb: [f64; 3],
    }
    match serde_json::from_slice::<Option<Pick>>(bytes) {
        Ok(Some(Pick { rgb: [r, g, b] })) if [r, g, b].iter().all(|c| (0.0..=1.0).contains(c)) => (
            0,
            HashMap::from([(
                "color".into(),
                OwnedValue::try_from(Value::from((r, g, b))).unwrap(),
            )]),
        ),
        Ok(None) => (1, HashMap::new()),
        _ => (2, HashMap::new()),
    }
}

#[zbus::interface(name = "org.freedesktop.impl.portal.Screenshot")]
impl ScreenshotPortal {
    #[zbus(property, name = "version")]
    fn version(&self) -> u32 {
        2
    }

    async fn pick_color(
        &self,
        _handle: ObjectPath<'_>,
        _app_id: &str,
        _parent: &str,
        _options: HashMap<String, OwnedValue>,
    ) -> PortalReply {
        match tokio::task::spawn_blocking(|| {
            std::process::Command::new("niri")
                .args(["msg", "-j", "pick-color"])
                .output()
        })
        .await
        {
            Ok(Ok(out)) if out.status.success() => color_response(&out.stdout),
            _ => (2, HashMap::new()),
        }
    }

    async fn screenshot(
        &self,
        #[zbus(connection)] conn: &zbus::Connection,
        handle: ObjectPath<'_>,
        app_id: &str,
        parent: &str,
        options: HashMap<String, OwnedValue>,
    ) -> PortalReply {
        let Ok(proxy) = zbus::Proxy::new(
            conn,
            "org.freedesktop.impl.portal.desktop.wlr",
            DESKTOP,
            "org.freedesktop.impl.portal.Screenshot",
        )
        .await
        else {
            return (2, HashMap::new());
        };
        proxy
            .call("Screenshot", &(handle, app_id, parent, options))
            .await
            .unwrap_or_else(|_| (2, HashMap::new()))
    }
}

pub(super) struct PickerPortal {
    pub casts: Mutex<HashMap<String, mpsc::UnboundedSender<Vec<String>>>>,
    pub requests: mpsc::UnboundedSender<AppPickRequest>,
}

impl PickerPortal {
    async fn select(&self, choices: Vec<String>, title: &'static str, consent: bool) -> String {
        let (reply, result) = oneshot::channel();
        let (_keep_open, updates) = mpsc::unbounded();
        if self
            .requests
            .unbounded_send(AppPickRequest {
                choices,
                title,
                consent,
                screencast: !consent,
                multiple: false,
                updates,
                reply,
            })
            .is_err()
        {
            return String::new();
        }
        result.await.unwrap_or_default()
    }
}

#[zbus::interface(name = "io.github.tybar.Pickers")]
impl PickerPortal {
    async fn choose_cast(&self, path: String, choices: Vec<String>, multiple: bool) -> Vec<String> {
        let (reply, result) = oneshot::channel();
        let (sender, updates) = mpsc::unbounded();
        {
            let mut casts = self.casts.lock().unwrap();
            if choices.is_empty() || casts.contains_key(&path) {
                return vec![];
            }
            casts.insert(path.clone(), sender);
        }
        let title = if multiple {
            "Space to select · Enter to share"
        } else {
            "Share screen..."
        };
        let request = AppPickRequest {
            choices,
            title,
            multiple,
            screencast: true,
            consent: false,
            updates,
            reply,
        };
        let selected = if self.requests.unbounded_send(request).is_ok() {
            result.await.ok()
        } else {
            None
        };
        if self.casts.lock().unwrap().remove(&path).is_none() {
            return vec![];
        }
        match selected {
            Some(data) if multiple => serde_json::from_str(&data).unwrap_or_default(),
            Some(source) => vec![source],
            None => vec![],
        }
    }

    fn cancel_cast(&self, path: String) {
        self.casts.lock().unwrap().remove(&path);
    }

    async fn share_screen(&self, choices: Vec<String>) -> String {
        if choices.is_empty() {
            return String::new();
        }
        self.select(choices, "Share screen...", false).await
    }

    async fn input_capture(&self, app: &str, caps: u32) -> bool {
        let devices = match caps {
            1 => "keyboard",
            2 => "pointer",
            3 => "keyboard and pointer",
            _ => return false,
        };
        let app = if app.is_empty() { "Unknown app" } else { app };
        let allow = format!("Allow {devices} capture");
        self.select(
            vec![format!("Deny · {app}"), allow.clone()],
            "Input capture",
            true,
        )
        .await
            == allow
    }
}

pub fn choose_screen() -> anyhow::Result<()> {
    let choices = std::io::stdin().lines().collect::<Result<Vec<_>, _>>()?;
    if choices.is_empty() {
        return Ok(());
    }
    let conn = zbus::blocking::Connection::session()?;
    let proxy = zbus::blocking::Proxy::new(
        &conn,
        "org.freedesktop.impl.portal.desktop.tybar",
        DESKTOP,
        "io.github.tybar.Pickers",
    )?;
    let selection: String = proxy.call("ShareScreen", &(&choices,))?;
    if !selection.is_empty() && choices.contains(&selection) {
        println!("{selection}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures::StreamExt;

    #[test]
    fn niri_color_results() {
        let (status, values) = color_response(br#"{"rgb":[0.25,0.5,1.0]}"#);
        assert_eq!(status, 0);
        assert_eq!(
            <(f64, f64, f64)>::try_from(values["color"].try_clone().unwrap()).unwrap(),
            (0.25, 0.5, 1.0)
        );
        assert_eq!(color_response(b"null").0, 1);
        assert_eq!(color_response(br#"{"rgb":[0,0,2]}"#).0, 2);
    }

    #[tokio::test]
    async fn input_capture_requires_explicit_approval() {
        let (requests, mut rx) = mpsc::unbounded();
        let picker = PickerPortal {
            requests,
            casts: Default::default(),
        };
        assert!(!picker.input_capture("test", 4).await);
        for selected in [None, Some(0), Some(1)] {
            let prompt = picker.input_capture("test", 3);
            let respond = async {
                let req = rx.next().await.unwrap();
                assert!(req.consent);
                assert_eq!(
                    req.choices,
                    ["Deny · test", "Allow keyboard and pointer capture"]
                );
                if let Some(idx) = selected {
                    req.reply.send(req.choices[idx].clone()).unwrap();
                }
            };
            let (allowed, _) = tokio::join!(prompt, respond);
            assert_eq!(allowed, selected == Some(1));
        }
    }

    #[tokio::test]
    async fn screen_selection_preserves_source_line() {
        let (requests, mut rx) = mpsc::unbounded();
        let picker = PickerPortal {
            requests,
            casts: Default::default(),
        };
        let source = "Monitor: eDP-1";
        let (choice, _) = tokio::join!(picker.share_screen(vec![source.into()]), async {
            let req = rx.next().await.unwrap();
            req.reply.send(req.choices[0].clone()).unwrap();
        });
        assert_eq!(choice, source);
    }

    #[tokio::test]
    async fn cast_dialog_cancel_discards_pending_selection() {
        let (requests, mut rx) = mpsc::unbounded();
        let picker = PickerPortal {
            requests,
            casts: Default::default(),
        };
        let choose = picker.choose_cast("/test".into(), vec!["display".into()], true);
        let cancel = async {
            let mut req = rx.next().await.unwrap();
            assert!(req.multiple);
            picker.cancel_cast("/test".into());
            assert!(req.updates.next().await.is_none());
            req.reply.send(r#"["display"]"#.into()).unwrap();
        };
        let (result, _) = tokio::join!(choose, cancel);
        assert!(result.is_empty());
    }
}
