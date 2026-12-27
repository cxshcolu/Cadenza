// desktop file pickers and clipboard

use std::path::PathBuf;

pub(crate) const MOBILE: bool = false;

pub(crate) async fn pick_file(title: &str, kind: &str, extensions: &[&str]) -> Option<PathBuf> {
    rfd::AsyncFileDialog::new()
        .set_title(title)
        .add_filter(kind, extensions)
        .pick_file()
        .await
        .map(|f| f.path().to_path_buf())
}

pub(crate) async fn pick_files(title: &str, kind: &str, extensions: &[&str]) -> Vec<PathBuf> {
    rfd::AsyncFileDialog::new()
        .set_title(title)
        .add_filter(kind, extensions)
        .pick_files()
        .await
        .map(|list| list.into_iter().map(|f| f.path().to_path_buf()).collect())
        .unwrap_or_default()
}

pub(crate) fn pick_file_now(title: &str, kind: &str, extensions: &[&str]) -> Option<PathBuf> {
    rfd::FileDialog::new()
        .set_title(title)
        .add_filter(kind, extensions)
        .pick_file()
}

pub(crate) async fn pick_folder(title: &str) -> Option<PathBuf> {
    rfd::AsyncFileDialog::new()
        .set_title(title)
        .pick_folder()
        .await
        .map(|f| f.path().to_path_buf())
}

pub(crate) async fn save_file(title: &str, name: &str, kind: &str, extensions: &[&str]) -> Option<PathBuf> {
    rfd::AsyncFileDialog::new()
        .set_title(title)
        .set_file_name(name)
        .add_filter(kind, extensions)
        .save_file()
        .await
        .map(|f| f.path().to_path_buf())
}

pub(crate) fn save_file_now(title: &str, name: &str, kind: &str, extensions: &[&str]) -> Option<PathBuf> {
    rfd::FileDialog::new()
        .set_title(title)
        .set_file_name(name)
        .add_filter(kind, extensions)
        .save_file()
}

pub(crate) fn copy_text(text: String) -> bool {
    arboard::Clipboard::new().and_then(|mut c| c.set_text(text)).is_ok()
}

pub(crate) fn copy_image(width: usize, height: usize, rgba: Vec<u8>) -> bool {
    let img = arboard::ImageData {
        width,
        height,
        bytes: std::borrow::Cow::Owned(rgba),
    };
    arboard::Clipboard::new().and_then(|mut c| c.set_image(img)).is_ok()
}

pub(crate) fn reveal_in_explorer(path: &std::path::Path) {
    #[cfg(target_os = "windows")]
    {
        let _ = std::process::Command::new("explorer")
            .arg(format!("/select,{}", path.display()))
            .spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open").arg("-R").arg(path).spawn();
    }
    #[cfg(target_os = "linux")]
    {
        if let Some(parent) = path.parent() {
            let _ = std::process::Command::new("xdg-open").arg(parent).spawn();
        }
    }
}

pub(crate) fn paste_text() -> Option<String> {
    arboard::Clipboard::new().and_then(|mut c| c.get_text()).ok()
}
