// the app's own updates, a quiet check at start, a popup when there's something newer, and the updates card in settings

use super::alert::{Alert, AlertAction};
use super::settings::{action_pill, card_group, light_badge, row_divider, section_title, toggle_row};
use super::settings_prefs::{auto_update_check, pref_bool, set_pref};
use super::Shell;
use crate::backend::UpdateNews;
use crate::theme::{bold, font, TEXT, TEXT_SECONDARY};
use crate::ui::{col, id, row, text, El, Ui};
use cadenza_core::updater::{Prepared, Release};
use serde_json::json;

pub(crate) const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Default)]
pub(crate) struct UpdateState {
    // the start-up check runs once, after settings arrive
    started: bool,
    checking: bool,
    last_manual: bool,
    available: Option<Release>,
    progress: Option<f32>,
    ready: Option<Prepared>,
    note: Option<String>,
}

fn unix_now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

impl Shell {
    // asks GitHub Releases (cxshcolu/Cadenza) for anything newer than the running version
    pub(crate) fn check_update(&mut self, manual: bool) {
        if self.update.checking || self.update.progress.is_some() {
            return;
        }
        self.update.checking = true;
        self.update.last_manual = manual;
        self.update.note = None;
        let previews = pref_bool(&self.settings, &["updates", "previews"], false);
        self.backend.check_update(previews, manual);
    }

    // quiet check once at start-up when automatic update checks are enabled
    pub(crate) fn maybe_check_update(&mut self) {
        if self.update.started {
            return;
        }
        self.update.started = true;
        if auto_update_check(&self.settings) {
            self.check_update(false);
        }
    }

    // snoozes the startup update popup for 24 hours while still keeping it available in Preferences -> Advanced
    pub(crate) fn snooze_update_24h(&mut self) {
        let until = unix_now_secs().saturating_add(86_400);
        set_pref(&mut self.settings, &["updates", "snoozeUntil"], json!(until));
        self.backend.update_settings(self.settings.clone());
        self.toast("We'll remind you about this update in 24 hours.".into());
    }

    pub(crate) fn accept_update(&mut self, news: UpdateNews) {
        match news {
            UpdateNews::Available(release) => {
                self.update.checking = false;
                self.update.note = None;
                let snooze_until = self
                    .settings
                    .prefs
                    .get("updates")
                    .and_then(|u| u.get("snoozeUntil"))
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0);
                let snoozed = !self.update.last_manual && unix_now_secs() < snooze_until;
                if !snoozed {
                    let message = if release.notes.trim().is_empty() {
                        format!("Cadenza {} is ready to install. You're currently on version {VERSION}.", release.version)
                    } else {
                        release.notes.clone()
                    };
                    self.alert = Some(Alert::news(
                        format!("Cadenza {} is available", release.version),
                        message,
                        vec![AlertAction::InstallUpdate, AlertAction::UpdateLater, AlertAction::UpdateRemindLater],
                    ));
                }
                self.update.available = Some(release);
            }
            UpdateNews::UpToDate { manual } => {
                self.update.checking = false;
                self.update.note = manual.then(|| format!("You're on the newest version, {VERSION}."));
            }
            UpdateNews::CheckFailed { message, manual } => {
                self.update.checking = false;
                self.update.note = manual.then_some(message);
            }
            UpdateNews::Progress(p) => self.update.progress = Some(p),
            UpdateNews::Ready(prepared) => {
                self.update.progress = None;
                self.update.ready = Some(prepared);
                self.install_update();
            }
            UpdateNews::Failed(message) => {
                self.update.progress = None;
                self.update.note = Some(message.clone());
                self.alert = Some(Alert::problem("The update didn't finish", message, vec![AlertAction::Dismiss]));
            }
        }
    }

    // downloads the update, then puts it in place and restarts into it
    pub(crate) fn install_update(&mut self) {
        // On Windows, if CadenzaSetup.exe lives in %APPDATA%\Cadenza, hand off to it for a 1-click guided update
        #[cfg(windows)]
        if self.update.ready.is_none() && self.update.progress.is_none() && self.update.available.is_some() {
            if let Some(appdata) = std::env::var_os("APPDATA") {
                let setup = std::path::PathBuf::from(appdata).join("Cadenza").join("CadenzaSetup.exe");
                if setup.exists() && std::process::Command::new(&setup).arg("--update").spawn().is_ok() {
                    self.window_request = Some(super::WindowRequest::Quit);
                    return;
                }
            }
        }
        if let Some(prepared) = self.update.ready.take() {
            match cadenza_core::updater::install(&prepared) {
                Ok(()) => self.window_request = Some(super::WindowRequest::Quit),
                Err(message) => {
                    self.update.note = Some(message.clone());
                    self.alert = Some(Alert::problem("The update needs a hand", message, vec![AlertAction::Dismiss]));
                }
            }
            return;
        }
        if self.update.progress.is_some() {
            return;
        }
        let Some(release) = self.update.available.clone() else {
            self.check_update(true);
            return;
        };
        if release.asset_url.is_none() {
            let _ = cadenza_core::integrations::open_in_browser(&release.page);
            self.toast("There's no download for this computer yet, so the release page is open in your browser.".into());
            return;
        }
        self.update.progress = Some(0.0);
        self.toast(format!("Downloading Cadenza {}...", release.version));
        self.backend.download_update(release);
    }
}

// the updates card in settings, advanced
pub(super) fn section<'a>(shell: &mut Shell, ui: &mut Ui, dirty: &mut bool) -> El<'a> {
    if ui.clicked(id("upd-check")) {
        if shell.update.available.is_some() {
            shell.install_update();
        } else {
            shell.check_update(true);
        }
    }
    let auto = auto_update_check(&shell.settings);
    let previews = pref_bool(&shell.settings, &["updates", "previews"], false);
    let (r_auto, f_auto) = toggle_row(ui, id("upd-auto"), Some("update"), "Check automatically", auto);
    let (r_prev, f_prev) = toggle_row(ui, id("upd-previews"), Some("flask"), "Include previews", previews);
    if f_auto {
        set_pref(&mut shell.settings, &["updates", "autoCheck"], json!(!auto));
        *dirty = true;
    }
    if f_prev {
        set_pref(&mut shell.settings, &["updates", "previews"], json!(!previews));
        *dirty = true;
    }
    let state = &shell.update;
    let (line, button) = match (&state.available, state.progress) {
        (_, Some(p)) => (format!("Downloading... {}%", (p * 100.0).round() as i32), "Downloading"),
        (Some(r), None) => (format!("Cadenza {} is ready to download", r.version), "Update now"),
        (None, None) if state.checking => ("Checking...".to_string(), "Checking"),
        (None, None) => (state.note.clone().unwrap_or_else(|| format!("You're on version {VERSION}")), "Check now"),
    };
    let head = row()
        .w_full()
        .px(14.0)
        .py(12.0)
        .gap(12.0)
        .align_center()
        .child(light_badge("cadenza"))
        .child(col().grow(1.0).min_w(0.0).gap(2.0).child(text(format!("Cadenza {VERSION}"), bold(14.0, TEXT))).child(text(line, font(12.5, TEXT_SECONDARY).lines(2))))
        .child(action_pill(ui, id("upd-check"), button, false, shell.update.available.is_some()));
    col()
        .w_full()
        .child(section_title("Updates"))
        .child(card_group().child(head).child(row_divider()).child(r_auto).child(row_divider()).child(r_prev))
}
