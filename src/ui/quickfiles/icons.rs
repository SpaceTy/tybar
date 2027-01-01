use std::path::{Path, PathBuf};

use gpui::{div, img, prelude::*, px, Context, Render, Window};

use super::files::FONT;

fn file_icon_name(path: &Path, folder: bool) -> &'static str {
    if folder {
        return "folder";
    }
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase());
    match ext.as_deref() {
        Some("png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" | "bmp" | "ico" | "avif") => {
            "image-x-generic"
        }
        Some("mp4" | "mkv" | "webm" | "mov" | "avi" | "flv" | "wmv") => "video-x-generic",
        Some("mp3" | "wav" | "flac" | "ogg" | "m4a" | "aac" | "opus") => "audio-x-generic",
        Some("zip" | "tar" | "gz" | "xz" | "bz2" | "7z" | "rar" | "zst") => "package-x-generic",
        Some("pdf") => "application-pdf",
        Some("doc" | "docx" | "odt" | "rtf") => "x-office-document",
        Some("txt" | "md" | "tex") => "text-x-generic",
        Some("xls" | "xlsx" | "ods" | "csv") => "x-office-spreadsheet",
        Some("ppt" | "pptx" | "odp") => "x-office-presentation",
        Some(
            "rs" | "py" | "js" | "ts" | "tsx" | "jsx" | "c" | "cpp" | "h" | "hpp" | "go" | "java"
            | "sh" | "toml" | "yaml" | "yml" | "json" | "html" | "css" | "sql" | "lua" | "zig",
        ) => "text-x-script",
        Some("appimage" | "deb" | "rpm" | "pkg" | "iso" | "bin") => "application-x-executable",
        _ => "text-x-generic",
    }
}

pub(super) fn resolve_file_icon(path: &Path, folder: bool) -> Option<PathBuf> {
    let name = file_icon_name(path, folder);
    crate::tray::resolve_icon_path(name, "").or_else(|| {
        (!folder)
            .then(|| crate::tray::resolve_icon_path("text-x-generic", ""))
            .flatten()
    })
}

pub(super) fn file_icon(path: &Path, folder: bool) -> (&'static str, gpui::Rgba) {
    if folder {
        return ("📁", crate::config::accent_color());
    }
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase());
    match ext.as_deref() {
        Some("png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" | "bmp" | "ico" | "avif") => {
            ("🖼", crate::config::disk_color())
        }
        Some("mp4" | "mkv" | "webm" | "mov" | "avi" | "flv" | "wmv") => {
            ("🎬", crate::config::danger_color())
        }
        Some("mp3" | "wav" | "flac" | "ogg" | "m4a" | "aac" | "opus") => {
            ("🎵", crate::config::secondary_accent_color())
        }
        Some("zip" | "tar" | "gz" | "xz" | "bz2" | "7z" | "rar" | "zst") => {
            ("📦", crate::config::power_color())
        }
        Some("pdf") => ("📕", crate::config::danger_color()),
        Some("doc" | "docx" | "odt" | "rtf" | "txt" | "md" | "tex") => {
            ("📝", crate::config::accent_color())
        }
        Some("xls" | "xlsx" | "ods" | "csv") => ("📊", crate::config::success_color()),
        Some("ppt" | "pptx" | "odp") => ("📽", crate::config::power_color()),
        Some(
            "rs" | "py" | "js" | "ts" | "tsx" | "jsx" | "c" | "cpp" | "h" | "hpp" | "go" | "java"
            | "sh" | "toml" | "yaml" | "yml" | "json" | "html" | "css" | "sql" | "lua" | "zig",
        ) => ("💻", crate::config::power_color()),
        Some("appimage" | "deb" | "rpm" | "pkg" | "iso" | "bin") => {
            ("⚙", crate::config::text_color_alpha(0xcc))
        }
        _ => ("📄", crate::config::text_color_alpha(0xaa)),
    }
}

pub(super) struct DraggedFile {
    pub path: PathBuf,
    pub folder: bool,
    pub name: String,
    pub icon: &'static str,
    pub icon_path: Option<PathBuf>,
}

impl Render for DraggedFile {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let icon_el = if let Some(path) = self.icon_path.clone() {
            img(path).w(px(16.)).h(px(16.)).flex_none().into_any_element()
        } else {
            div().child(self.icon).into_any_element()
        };
        div()
            .flex()
            .items_center()
            .gap(px(6.))
            .px(px(10.))
            .py(px(6.))
            .rounded_md()
            .bg(crate::config::background_color())
            .border_1()
            .border_color(crate::config::text_color_alpha(0x33))
            .text_color(crate::config::text_color())
            .text_size(px(FONT))
            .child(icon_el)
            .child(self.name.clone())
    }
}
