use std::sync::Arc;
use serde::Deserialize;
use tokio::sync::mpsc::UnboundedSender;
use winit::event_loop::ActiveEventLoop;
use winit::window::WindowId;

#[cfg(not(any(target_os = "android", target_os = "ios")))]
mod imp {
    use super::*;
    use wry::{Rect, WebView, WebViewBuilder};

    pub struct PlatformWebView {
        pub window: winit::window::Window,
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

            Ok(Self { window, webview })
        }

        pub fn window_id(&self) -> Option<WindowId> {
            Some(self.window.id())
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