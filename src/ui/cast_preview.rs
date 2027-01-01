//! Live local previews. The chooser owns the control pipe for the selected source.
use gpui::RenderImage;
use std::{process::Command, sync::Arc};

pub enum Source<'a> {
    Output(&'a str),
    Window(u64),
    Dynamic,
    Unknown,
}

pub fn source(label: &str) -> Source<'_> {
    if label == "Niri Dynamic Cast Target" {
        return Source::Dynamic;
    }
    if let Some(output) = label
        .strip_prefix("Display · ")
        .and_then(|s| s.split_once(" · ").map(|v| v.0))
        .or_else(|| label.strip_prefix("Monitor: "))
    {
        if !output.is_empty() {
            return Source::Output(output);
        }
    }
    if let Some(id) = label
        .strip_prefix("Window · ")
        .and_then(|s| s.rsplit_once(" · #"))
        .and_then(|(_, id)| id.parse().ok())
    {
        return Source::Window(id);
    }
    Source::Unknown
}

pub fn stream(
    label: String,
) -> (
    futures::channel::oneshot::Receiver<std::process::ChildStdin>,
    futures::channel::mpsc::Receiver<Arc<RenderImage>>,
) {
    use std::{io::Read, process::Stdio};
    let (control, owner) = futures::channel::oneshot::channel();
    let (mut frames, receiver) = futures::channel::mpsc::channel(1);
    std::thread::spawn(move || {
        let mut command = Command::new("/usr/lib/tybar-cast");
        match source(&label) {
            Source::Window(id) => command.arg("--preview-window").arg(id.to_string()),
            Source::Output(name) => command.arg("--preview-output").arg(name),
            _ => return,
        };
        let Ok(mut child) = command.stdin(Stdio::piped()).stdout(Stdio::piped()).spawn() else {
            return;
        };
        let mut stdout = child.stdout.take().unwrap();
        if control.send(child.stdin.take().unwrap()).is_ok() {
            while !frames.is_closed() {
                let mut pixels = vec![0; 480 * 270 * 4];
                if stdout.read_exact(&mut pixels).is_err() {
                    break;
                }
                let image = image::RgbaImage::from_raw(480, 270, pixels).unwrap();
                let frame = Arc::new(RenderImage::new([image::Frame::new(image)]));
                if frames.try_send(frame).is_err_and(|e| e.is_disconnected()) {
                    break;
                }
            }
        }
        drop(stdout);
        let _ = child.wait();
    });
    (owner, receiver)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn resolves_only_identifiable_sources() {
        assert!(matches!(
            source("Display · DP-1 · 1920×1080"),
            Source::Output("DP-1")
        ));
        assert!(matches!(source("Monitor: eDP-1"), Source::Output("eDP-1")));
        assert!(matches!(
            source("Window · app · title · #12 · #37"),
            Source::Window(37)
        ));
        assert!(matches!(
            source("Niri Dynamic Cast Target"),
            Source::Dynamic
        ));
        assert!(matches!(source("Window · Browser · Demo"), Source::Unknown));
    }
}
