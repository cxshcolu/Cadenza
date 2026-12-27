use std::sync::Arc;
use serde::Deserialize;
use tokio::sync::mpsc::UnboundedSender;
use winit::event_loop::ActiveEventLoop;
use winit::window::WindowId;

#[cfg(not(any(target_os = "android", target_os = "ios")))]
mod imp {
    use super::*;
    use wry::{Rect, WebContext, WebView, WebViewBuilder};

    pub struct PlatformWebView {
        pub window: Option<winit::window::Window>,
        pub _context: Option<WebContext>,
        pub webview: WebView,
    }

    impl PlatformWebView {
        pub fn open(
            event_loop: &ActiveEventLoop,
            url: &str,
            visible: bool,
            on_message: UnboundedSender<String>,
        ) -> Result<Self, String> {
            let attrs = winit::window::WindowAttributes::default()
                .with_title("Cadenza WebView")
                .with_inner_size(winit::dpi::LogicalSize::new(480.0, 640.0))
                .with_visible(visible);

            let window = event_loop
                .create_window(attrs)
                .map_err(|e| e.to_string())?;

            let webview = WebViewBuilder::new()
                .with_url(url)
                .with_ipc_handler(move |req| {
                    let _ = on_message.send(req.body().clone());
                })
                .build(&window)
                .map_err(|e| e.to_string())?;

            Ok(Self { window: Some(window), _context: None, webview })
        }

        /// Embeds a compact top-center notification-style WebView directly inside the main Cadenza window
        /// using a persistent WebView2 profile so Cloudflare Turnstile verifies cleanly.
        pub fn open_embedded_banner(
            parent: &winit::window::Window,
            url: &str,
            data_dir: std::path::PathBuf,
            logical_win_w: f64,
        ) -> Result<Self, String> {
            let _ = std::fs::create_dir_all(&data_dir);
            let mut ctx = WebContext::new(Some(data_dir));
            let bw = 324.0_f64;
            let bh = 86.0_f64;
            let bx = ((logical_win_w - bw) * 0.5).max(12.0);
            let by = 18.0_f64;
            let bounds = Rect {
                position: wry::dpi::Position::Logical(wry::dpi::LogicalPosition::new(bx, by)),
                size: wry::dpi::Size::Logical(wry::dpi::LogicalSize::new(bw, bh)),
            };
            let webview = WebViewBuilder::new_with_web_context(&mut ctx)
                .with_url(url)
                .with_bounds(bounds)
                .with_background_color((17, 19, 26, 255))
                .build_as_child(parent)
                .map_err(|e| e.to_string())?;

            Ok(Self { window: None, _context: Some(ctx), webview })
        }

        pub fn set_banner_position(&self, logical_win_w: f64) {
            let bw = 324.0_f64;
            let bh = 86.0_f64;
            let bx = ((logical_win_w - bw) * 0.5).max(12.0);
            let by = 18.0_f64;
            let _ = self.webview.set_bounds(Rect {
                position: wry::dpi::Position::Logical(wry::dpi::LogicalPosition::new(bx, by)),
                size: wry::dpi::Size::Logical(wry::dpi::LogicalSize::new(bw, bh)),
            });
        }

        pub fn window_id(&self) -> Option<WindowId> {
            self.window.as_ref().map(|w| w.id())
        }

        pub fn eval(&self, js: &str) -> Result<(), String> {
            self.webview.evaluate_script(js).map_err(|e| e.to_string())
        }

        pub fn eval_with_result(
            &self,
            js: &str,
            callback: impl FnOnce(Result<String, String>) + Send + 'static,
        ) -> Result<(), String> {
            let cb = std::sync::Mutex::new(Some(callback));
            self.webview
                .evaluate_script_with_callback(js, move |raw_json| {
                    let parsed = serde_json::from_str::<String>(&raw_json)
                        .unwrap_or(raw_json);
                    if let Some(f) = cb.lock().unwrap().take() {
                        f(Ok(parsed));
                    }
                })
                .map_err(|e| e.to_string())
        }

        pub fn resize(&self, width: u32, height: u32) {
            let _ = self.webview.set_bounds(Rect {
                position: wry::dpi::Position::Physical(wry::dpi::PhysicalPosition::new(0, 0)),
                size: wry::dpi::Size::Physical(wry::dpi::PhysicalSize::new(width, height)),
            });
        }

        pub fn poll_events(&self) {}
    }
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub struct WebViewHost {
    inner: imp::PlatformWebView,
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
impl WebViewHost {
    pub fn open(
        event_loop: &ActiveEventLoop,
        url: &str,
        visible: bool,
        on_message: UnboundedSender<String>,
    ) -> Result<Self, String> {
        imp::PlatformWebView::open(event_loop, url, visible, on_message)
            .map(|inner| Self { inner })
    }

    pub fn open_embedded_banner(
        parent: &winit::window::Window,
        url: &str,
        data_dir: std::path::PathBuf,
        logical_win_w: f64,
    ) -> Result<Self, String> {
        imp::PlatformWebView::open_embedded_banner(parent, url, data_dir, logical_win_w)
            .map(|inner| Self { inner })
    }

    pub fn set_banner_position(&self, logical_win_w: f64) {
        self.inner.set_banner_position(logical_win_w);
    }

    pub fn window_id(&self) -> Option<WindowId> {
        self.inner.window_id()
    }

    pub fn eval(&self, js: &str) -> Result<(), String> {
        self.inner.eval(js)
    }

    pub fn eval_with_result(
        &self,
        js: &str,
        callback: impl FnOnce(Result<String, String>) + Send + 'static,
    ) -> Result<(), String> {
        self.inner.eval_with_result(js, callback)
    }

    pub fn resize(&self, width: u32, height: u32) {
        self.inner.resize(width, height);
    }

    pub fn poll_events(&self) {
        self.inner.poll_events();
    }
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum WebViewIpcPayload {
    Attestation { token: String },
}

pub fn spawn_webview_bridge(
    innertube: Arc<cadenza_core::youtube::innertube::InnerTube>,
    mut rx: tokio::sync::mpsc::UnboundedReceiver<String>,
) {
    tokio::spawn(async move {
        while let Some(raw) = rx.recv().await {
            if let Ok(WebViewIpcPayload::Attestation { token }) = serde_json::from_str(&raw) {
                if token.is_empty() {
                    innertube.reset_po_token().await;
                } else {
                    innertube.set_po_token(token).await;
                }
            }
        }
    });
}
