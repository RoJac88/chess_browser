//! Self-update over `tauri-plugin-updater`: checks the `latest.json` of the
//! newest GitHub release and, once the user accepts, downloads the package
//! this copy was installed from, installs it and restarts.
//!
//! The commands wrap the plugin's Rust API instead of exposing its own
//! commands, because installing replaces the running app without closing its
//! windows one by one: the unsaved-changes and running-task guards never get
//! a say, so [`install_update`] checks both itself.
//!
//! The release side (signing, `latest.json`) is described in
//! `doc/releasing.md`.

use std::collections::HashSet;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::utils::config::BundleType;
use tauri::utils::platform::bundle_type;
use tauri::{AppHandle, Manager};
use tauri_plugin_updater::{Error as UpdaterError, Update, UpdaterExt};
use tauri_specta::Event;

use crate::error::{task_panicked, CommandError};
use crate::events::{UpdateProgress, UpdateProgressDto};
use crate::AppState;

const RELEASES_URL: &str = "https://github.com/RoJac88/chess_browser/releases";

/// Bounds the check only; a download may take as long as it needs.
const CHECK_TIMEOUT: Duration = Duration::from_secs(15);

/// Minimum interval between two `update-progress` emissions.
const PROGRESS_EMIT_INTERVAL: Duration = Duration::from_millis(120);

/// A release newer than the running app.
#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct AppUpdateDto {
    pub version: String,
    pub current_version: String,
    /// Plain-text summary of the release.
    pub notes: Option<String>,
    pub release_url: String,
    /// False when this copy cannot replace itself (built from source, or
    /// repackaged by a distribution); the user has to download the release.
    pub can_install: bool,
    /// The update is already on disk and only a restart is missing.
    pub installed: bool,
}

/// The update found by the last check, and how far installing it got.
struct Pending {
    update: Update,
    /// Kept when the install could not go ahead, so that a retry does not
    /// download it again.
    package: Option<Arc<Vec<u8>>>,
    installed: bool,
}

#[derive(Default)]
pub struct UpdateManager {
    pending: Mutex<Option<Pending>>,
    /// Held for the whole of [`install_update`], which must not run twice.
    installing: tokio::sync::Mutex<()>,
    cancel_download: tokio::sync::Notify,
    /// Labels of the windows whose game has unsaved changes.
    unsaved_windows: Mutex<HashSet<String>>,
}

impl UpdateManager {
    fn set_unsaved(&self, label: &str, unsaved: bool) {
        let mut windows = self.unsaved_windows.lock().unwrap();
        if unsaved {
            windows.insert(label.to_string());
        } else {
            windows.remove(label);
        }
    }

    pub fn window_destroyed(&self, label: &str) {
        self.set_unsaved(label, false);
    }

    /// Updates the pending entry, unless a later check replaced it with
    /// another release.
    fn update_pending(&self, version: &str, change: impl FnOnce(&mut Pending)) {
        if let Some(pending) = self.pending.lock().unwrap().as_mut() {
            if pending.update.version == version {
                change(pending);
            }
        }
    }
}

/// Whether the package manager `query` belongs to owns the running
/// executable. A package carries its type in the binary even after a
/// distribution repackages it (the AUR does this with `.deb` files), and
/// then this system's `dpkg` or `rpm` must not touch it.
fn owns_executable(query: &[&str]) -> bool {
    let Ok(exe) = tauri::utils::platform::current_exe() else {
        return false;
    };
    Command::new(query[0])
        .args(&query[1..])
        .arg(exe)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

/// Whether the updater can replace this copy of the app.
///
/// The plugin treats an unknown Linux package as an AppImage and overwrites
/// the running executable with one, which would destroy a binary built from
/// source, so anything unrecognised must answer no here.
fn can_self_update(
    bundle: Option<BundleType>,
    running_as_appimage: bool,
    owned_by: impl Fn(&[&str]) -> bool,
) -> bool {
    match bundle {
        Some(BundleType::Nsis | BundleType::Msi) => true,
        // An unpacked AppImage has the same marker but no file to replace.
        Some(BundleType::AppImage) => running_as_appimage,
        Some(BundleType::Deb) => owned_by(&["dpkg", "-S"]),
        Some(BundleType::Rpm) => owned_by(&["rpm", "-qf"]),
        _ => false,
    }
}

#[cfg(target_os = "linux")]
fn running_as_appimage(app: &AppHandle) -> bool {
    app.env().appimage.is_some()
}

#[cfg(not(target_os = "linux"))]
fn running_as_appimage(_app: &AppHandle) -> bool {
    false
}

fn can_install(app: &AppHandle) -> bool {
    can_self_update(bundle_type(), running_as_appimage(app), owns_executable)
}

fn check_error(error: UpdaterError) -> CommandError {
    let message = match error {
        UpdaterError::Reqwest(_) => {
            "GitHub could not be reached. Check your internet connection and try again.".to_string()
        }
        UpdaterError::ReleaseNotFound => {
            "The latest release has no update information.".to_string()
        }
        UpdaterError::TargetNotFound(_) | UpdaterError::TargetsNotFound(_) => {
            "The latest release has no package for this system.".to_string()
        }
        other => other.to_string(),
    };
    CommandError::new("update_check_failed", message)
}

fn install_error(error: UpdaterError) -> CommandError {
    let message = match error {
        UpdaterError::Reqwest(_) | UpdaterError::Network(_) => {
            "The update could not be downloaded. Check your internet connection and try again."
                .to_string()
        }
        UpdaterError::Minisign(_)
        | UpdaterError::SignedVersionMismatch { .. }
        | UpdaterError::MissingSignedVersion => {
            format!("The download was rejected because its signature is not valid: {error}")
        }
        UpdaterError::AuthenticationFailed | UpdaterError::PackageInstallFailed => {
            "The package was not installed. The permission prompt may have been dismissed."
                .to_string()
        }
        other => format!("The update could not be installed: {other}"),
    };
    CommandError::new("update_failed", message)
}

/// Why the app must not be replaced or restarted right now, if anything.
fn blocker(tasks_active: bool, unsaved_games: usize) -> Option<CommandError> {
    let message = if unsaved_games > 0 {
        "A game has unsaved changes. Save or close it, then try again."
    } else if tasks_active {
        "Background tasks are still running. Wait for them or cancel them in the Tasks tab, \
         then try again."
    } else {
        return None;
    };
    Some(CommandError::new("update_blocked", message))
}

fn ensure_idle(state: &AppState) -> Result<(), CommandError> {
    let unsaved_games = state.updates.unsaved_windows.lock().unwrap().len();
    blocker(state.tasks.has_active(), unsaved_games).map_or(Ok(()), Err)
}

/// Looks for a release newer than the running app. `automatic` marks the
/// check at startup, which development builds skip.
#[tauri::command]
#[specta::specta]
pub async fn check_for_update(
    app: AppHandle,
    automatic: bool,
    state: tauri::State<'_, AppState>,
) -> Result<Option<AppUpdateDto>, CommandError> {
    if automatic && cfg!(debug_assertions) {
        return Ok(None);
    }
    let exiting = app.clone();
    let update = app
        .updater_builder()
        .timeout(CHECK_TIMEOUT)
        // On Windows the installer ends the process without `RunEvent::Exit`.
        .on_before_exit(move || crate::kill_engine_processes(&exiting.state::<AppState>()))
        .build()
        .map_err(check_error)?
        .check()
        .await
        .map_err(check_error)?;
    let Some(update) = update else {
        return Ok(None);
    };
    // Asks the package manager, so keep it off the async runtime.
    let can_install = tauri::async_runtime::spawn_blocking(move || can_install(&app))
        .await
        .map_err(task_panicked)?;

    let mut pending = state.updates.pending.lock().unwrap();
    // The same release again keeps its download and its installed state.
    let previous = pending
        .take()
        .filter(|previous| previous.update.version == update.version);
    let (package, installed) = previous
        .map(|previous| (previous.package, previous.installed))
        .unwrap_or_default();
    let dto = AppUpdateDto {
        version: update.version.clone(),
        current_version: update.current_version.clone(),
        notes: update.body.clone().filter(|notes| !notes.trim().is_empty()),
        release_url: format!("{RELEASES_URL}/tag/v{}", update.version),
        can_install,
        installed,
    };
    *pending = Some(Pending {
        update,
        package,
        installed,
    });
    Ok(Some(dto))
}

async fn download(
    app: &AppHandle,
    state: &AppState,
    update: &Update,
) -> Result<Vec<u8>, CommandError> {
    let mut downloaded = 0u64;
    let mut last_emit: Option<Instant> = None;
    let transfer = update.download(
        |chunk, total| {
            downloaded += chunk as u64;
            if last_emit.is_some_and(|at| at.elapsed() < PROGRESS_EMIT_INTERVAL) {
                return;
            }
            last_emit = Some(Instant::now());
            let _ = UpdateProgress(UpdateProgressDto {
                downloaded,
                total,
                installing: false,
            })
            .emit(app);
        },
        || {},
    );
    tokio::select! {
        result = transfer => result.map_err(install_error),
        () = state.updates.cancel_download.notified() => {
            Err(CommandError::new("cancelled", "The download was cancelled."))
        }
    }
}

/// Downloads and installs the update found by the last check, then restarts
/// the app. Fails with `update_blocked` while a game has unsaved changes or
/// a task is running; calling it again resumes where it stopped.
#[tauri::command]
#[specta::specta]
pub async fn install_update(
    app: AppHandle,
    state: tauri::State<'_, AppState>,
) -> Result<(), CommandError> {
    let updates = &state.updates;
    let _installing = updates.installing.try_lock().map_err(|_| {
        CommandError::new("update_failed", "The update is already being installed.")
    })?;
    let (update, package, installed) = {
        let pending = updates.pending.lock().unwrap();
        let pending = pending
            .as_ref()
            .ok_or_else(|| CommandError::new("update_failed", "Check for updates first."))?;
        (
            pending.update.clone(),
            pending.package.clone(),
            pending.installed,
        )
    };

    // Before anything else: a long download should not end in a refusal.
    ensure_idle(&state)?;
    if !installed {
        let permitted = {
            let app = app.clone();
            tauri::async_runtime::spawn_blocking(move || can_install(&app))
                .await
                .map_err(task_panicked)?
        };
        if !permitted {
            return Err(CommandError::new(
                "update_failed",
                "This copy of Chess Browser cannot update itself.",
            ));
        }
        let package = match package {
            Some(package) => package,
            None => {
                let package = Arc::new(download(&app, &state, &update).await?);
                updates.update_pending(&update.version, |pending| {
                    pending.package = Some(package.clone());
                });
                package
            }
        };
        // Other windows stay usable during the download.
        ensure_idle(&state)?;
        let size = package.len() as u64;
        let _ = UpdateProgress(UpdateProgressDto {
            downloaded: size,
            total: Some(size),
            installing: true,
        })
        .emit(&app);
        let version = update.version.clone();
        // Blocks on the installer and its password prompt. On Windows it
        // ends the process, and the installer starts the new version.
        tauri::async_runtime::spawn_blocking(move || update.install(package.as_slice()))
            .await
            .map_err(task_panicked)?
            .map_err(install_error)?;
        updates.update_pending(&version, |pending| {
            pending.installed = true;
            pending.package = None;
        });
        // Work may have started while the password prompt was open.
        ensure_idle(&state)?;
    }
    app.request_restart();
    Ok(())
}

/// Stops the download of a running [`install_update`], which then fails with
/// `cancelled`. Does nothing once the installer has started.
#[tauri::command]
#[specta::specta]
pub fn cancel_update_download(state: tauri::State<'_, AppState>) {
    // `notify_waiters` stores no permit, so a late click cannot cancel the
    // next download.
    state.updates.cancel_download.notify_waiters();
}

/// Mirrors a game window's unsaved state for [`install_update`].
#[tauri::command]
#[specta::specta]
pub fn set_unsaved_changes(
    window: tauri::WebviewWindow,
    unsaved: bool,
    state: tauri::State<'_, AppState>,
) {
    state.updates.set_unsaved(window.label(), unsaved);
}

#[cfg(test)]
mod tests {
    use super::*;

    const OWNED: fn(&[&str]) -> bool = |_| true;
    const NOT_OWNED: fn(&[&str]) -> bool = |_| false;

    #[test]
    fn windows_installers_update_themselves() {
        assert!(can_self_update(Some(BundleType::Nsis), false, NOT_OWNED));
        assert!(can_self_update(Some(BundleType::Msi), false, NOT_OWNED));
    }

    /// The plugin would overwrite the executable with an AppImage.
    #[test]
    fn source_builds_never_update_themselves() {
        assert!(!can_self_update(None, false, OWNED));
        assert!(!can_self_update(None, true, OWNED));
    }

    #[test]
    fn unpacked_appimages_do_not_update_themselves() {
        assert!(can_self_update(Some(BundleType::AppImage), true, NOT_OWNED));
        assert!(!can_self_update(Some(BundleType::AppImage), false, OWNED));
    }

    #[test]
    fn linux_packages_ask_their_own_package_manager() {
        for (bundle, manager) in [(BundleType::Deb, "dpkg"), (BundleType::Rpm, "rpm")] {
            assert!(can_self_update(Some(bundle.clone()), false, |query| {
                query[0] == manager
            }));
            assert!(!can_self_update(Some(bundle), false, |query| {
                query[0] != manager
            }));
        }
    }

    /// A missing package manager is the normal case on other distributions.
    #[test]
    fn a_missing_package_manager_owns_nothing() {
        assert!(!owns_executable(&["chess-browser-no-such-command", "-S"]));
    }

    #[test]
    fn unsaved_games_and_active_tasks_block_the_install() {
        assert!(blocker(false, 0).is_none());
        let tasks = blocker(true, 0).expect("active tasks block");
        assert!(tasks.to_string().contains("tasks"));
        let unsaved = blocker(true, 2).expect("unsaved games block");
        assert!(unsaved.to_string().contains("unsaved"));
    }

    #[test]
    fn closing_a_window_clears_its_unsaved_state() {
        let updates = UpdateManager::default();
        updates.set_unsaved("game-1", true);
        updates.set_unsaved("game-2", true);
        updates.set_unsaved("game-2", false);
        assert_eq!(updates.unsaved_windows.lock().unwrap().len(), 1);
        updates.window_destroyed("game-1");
        assert!(updates.unsaved_windows.lock().unwrap().is_empty());
    }
}
