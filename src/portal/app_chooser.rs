use std::collections::HashMap;

use futures::channel::mpsc;
use tokio::sync::oneshot;
use zbus::zvariant::{ObjectPath, OwnedValue};

pub struct AppPickRequest {
    pub title: &'static str,
    pub consent: bool,
    pub screencast: bool,
    pub multiple: bool,
    pub choices: Vec<String>,
    pub updates: mpsc::UnboundedReceiver<Vec<String>>,
    pub reply: oneshot::Sender<String>,
}

pub(super) struct AppChooserPortal {
    pub requests: mpsc::UnboundedSender<AppPickRequest>,
}

struct PendingChoice {
    updates: mpsc::UnboundedSender<Vec<String>>,
}

#[zbus::interface(name = "org.freedesktop.impl.portal.Request")]
impl PendingChoice {
    fn close(&self) {
        self.updates.close_channel();
    }
}

#[zbus::interface(name = "org.freedesktop.impl.portal.AppChooser")]
impl AppChooserPortal {
    async fn choose_application(
        &self,
        #[zbus(object_server)] server: &zbus::ObjectServer,
        handle: ObjectPath<'_>,
        _app_id: &str,
        _parent_window: &str,
        choices: Vec<String>,
        _options: HashMap<String, OwnedValue>,
    ) -> (u32, HashMap<String, OwnedValue>) {
        let (reply, result) = oneshot::channel();
        let (updates, receiver) = mpsc::unbounded();
        if !matches!(
            server.at(handle.clone(), PendingChoice { updates }).await,
            Ok(true)
        ) {
            return (2, HashMap::new());
        }
        let request = AppPickRequest {
            title: "Open with...",
            screencast: false,
            consent: false,
            multiple: false,
            choices,
            updates: receiver,
            reply,
        };
        let response = if self.requests.unbounded_send(request).is_err() {
            (2, HashMap::new())
        } else if let Ok(choice) = result.await {
            (
                0,
                HashMap::from([(
                    "choice".into(),
                    OwnedValue::from(zbus::zvariant::Str::from(choice)),
                )]),
            )
        } else {
            (1, HashMap::new())
        };
        let _ = server.remove::<PendingChoice, _>(handle).await;
        response
    }

    async fn update_choices(
        &self,
        #[zbus(object_server)] server: &zbus::ObjectServer,
        handle: ObjectPath<'_>,
        choices: Vec<String>,
    ) {
        if let Ok(request) = server.interface::<_, PendingChoice>(handle).await {
            let _ = request.get().await.updates.unbounded_send(choices);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures::StreamExt;

    #[tokio::test]
    async fn closing_request_ends_choice_updates() {
        let (updates, mut receiver) = mpsc::unbounded();
        let request = PendingChoice { updates };
        request
            .updates
            .unbounded_send(vec!["org.example.Editor".into()])
            .unwrap();
        assert_eq!(receiver.next().await.unwrap(), ["org.example.Editor"]);
        request.close();
        assert!(receiver.next().await.is_none());
    }
}
