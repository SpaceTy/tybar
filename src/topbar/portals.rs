use std::collections::HashSet;

use futures::StreamExt;
use gpui::{AppContext, Context};

use crate::ui::launcher_window::{LauncherStart, LauncherWidget};
use crate::ui::popup::{build_popup_window_options, right_aligned_placement, PopupWindowSpec};
use crate::ui::quickfiles::{Listing, Quickfiles};

use super::TopBar;

pub(super) fn spawn_portal_handlers(cx: &mut Context<TopBar>) {
    let (mut portal_rx, mut app_rx) = crate::portal::spawn_portals();
    cx.spawn(async move |this, cx| {
        while let Some(req) = app_rx.next().await {
            let apps = crate::launcher::portal_apps(req.choices);
            let Ok(open) = this.update(cx, |this, cx| {
                let distance = this
                    .positions
                    .get("quickfiles")
                    .map(|p| p.right_distance)
                    .unwrap_or(120.0);
                let text = gpui::WindowTextSystem::new(cx.text_system().clone());
                let width = crate::ui::launcher_window::picker_width(
                    &apps,
                    "",
                    0,
                    &text,
                    req.title,
                    req.multiple,
                    req.screencast,
                );
                let (margin, corners) = right_aligned_placement(distance, width);
                let height = crate::ui::launcher_window::launcher_widget_height(
                    apps.len(),
                    crate::launcher_max_height(cx),
                );
                let options = build_popup_window_options(
                    cx,
                    PopupWindowSpec::right(
                        "portal-picker",
                        "com.tybar.picker",
                        width,
                        height,
                        corners,
                        margin,
                    )
                    .resizable(true),
                );
                cx.open_window(options, move |window, cx| {
                    cx.new(move |cx| {
                        LauncherWidget::new(
                            window,
                            cx,
                            apps,
                            LauncherStart::Choose {
                                reply: req.reply,
                                title: req.title,
                                consent: req.consent,
                                multiple: req.multiple,
                                screencast: req.screencast,
                                corners,
                            },
                        )
                    })
                })
            }) else {
                break;
            };
            let Ok(handle) = open.await else { continue };
            let mut updates = req.updates;
            cx.spawn(async move |cx| {
                while let Some(ids) = updates.next().await {
                    if handle
                        .update(cx, |widget, _, cx| {
                            widget.replace_choices(crate::launcher::portal_apps(ids), cx)
                        })
                        .is_err()
                    {
                        return;
                    }
                }
                let _ = handle.update(cx, |widget, window, cx| widget.start_close(window, cx));
            })
            .detach();
        }
    })
    .detach();

    cx.spawn(async move |this, cx| {
        while let Some(req) = portal_rx.next().await {
            let Ok(config) = this.update(cx, |this, _| this.config.quickfiles.clone()) else {
                break;
            };
            let initial_path = req.initial_path;
            let save = req.save;
            let mut listing = cx
                .background_executor()
                .spawn(async move { Listing::initial_portal(config, initial_path, save) })
                .await;
            let open = this.update(cx, |this, cx| {
                if let Some(handle) = this.quickfiles_window.take() {
                    let _ = handle.update(cx, |w, window, cx| w.start_close(window, cx));
                }
                let right_distance = this
                    .positions
                    .get("quickfiles")
                    .map(|p| p.right_distance)
                    .unwrap_or(120.0);
                let (options, corners) = listing.portal_options(right_distance, cx);
                let pick_tx = Some(req.tx);
                cx.open_window(options, move |window, cx| {
                    cx.new(|cx| {
                        Quickfiles::new(
                            listing,
                            corners,
                            HashSet::new(),
                            pick_tx,
                            save,
                            window,
                            cx,
                        )
                    })
                })
            });
            if let Ok(task) = open {
                if let Ok(handle) = task.await {
                    let _ = this.update(cx, |this, _| this.quickfiles_window = Some(handle));
                }
            }
        }
    })
    .detach();
}
