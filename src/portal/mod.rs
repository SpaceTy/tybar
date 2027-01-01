mod app_chooser;
mod file_chooser;
mod picker;

use futures::channel::mpsc;

pub use app_chooser::AppPickRequest;
pub use file_chooser::FilePickRequest;
pub use picker::choose_screen;

use app_chooser::AppChooserPortal;
use file_chooser::FileChooserPortal;
use picker::{PickerPortal, ScreenshotPortal};

pub(super) const DESKTOP: &str = "/org/freedesktop/portal/desktop";

pub fn spawn_portals() -> (
    mpsc::UnboundedReceiver<FilePickRequest>,
    mpsc::UnboundedReceiver<AppPickRequest>,
) {
    let (apps, app_rx) = mpsc::unbounded();
    let (tx, rx) = mpsc::unbounded();
    let _ = std::thread::Builder::new()
        .name("tybar-portal".to_string())
        .spawn(move || {
            let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            else {
                eprintln!("Failed to create tokio runtime for tybar portal");
                return;
            };
            rt.block_on(async move {
                let portal = FileChooserPortal { requests: tx };
                let conn = match zbus::connection::Builder::session() {
                    Ok(b) => b
                        .name("org.freedesktop.impl.portal.desktop.tybar")
                        .ok()
                        .and_then(|b| b.serve_at(DESKTOP, portal).ok())
                        .and_then(|b| b.serve_at(DESKTOP, ScreenshotPortal).ok())
                        .and_then(|b| {
                            b.serve_at(
                                DESKTOP,
                                PickerPortal {
                                    requests: apps.clone(),
                                    casts: Default::default(),
                                },
                            )
                            .ok()
                        })
                        .and_then(|b| {
                            b.serve_at(DESKTOP, AppChooserPortal { requests: apps })
                                .ok()
                        }),
                    Err(e) => {
                        eprintln!("Failed to open session D-Bus for tybar portal: {e}");
                        return;
                    }
                };
                let Some(builder) = conn else {
                    eprintln!("Failed to configure tybar portal on session D-Bus");
                    return;
                };
                match builder.build().await {
                    Ok(_conn) => std::future::pending::<()>().await,
                    Err(e) => eprintln!("Failed to start tybar portal: {e}"),
                }
            });
        });
    (rx, app_rx)
}
