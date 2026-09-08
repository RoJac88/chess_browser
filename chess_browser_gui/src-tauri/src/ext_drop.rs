//! External OS file drag-and-drop on Windows.
//!
//! With Tauri's native drag-drop hook disabled (`dragDropEnabled: false`,
//! required so the app's internal HTML5 drag-and-drop works), WebView2 only
//! surfaces dropped files as web `File` objects — never paths. This module
//! bridges the gap: the frontend listener (`src/lib/externalDropBridge.ts`)
//! posts the dropped `File` objects to the host via
//! `chrome.webview.postMessageWithAdditionalObjects`, and the
//! `WebMessageReceived` handler installed here resolves every
//! `ICoreWebView2File` to its path and emits [`EXT_DROP_EVENT`] back to the
//! webview the drop happened in, where a pending drop await picks it up
//! (see `resolveExternalPaths` in `src/lib/externalDrop.ts`).
//!
//! Every webview gets the handler via the plugin's `on_webview_ready` hook,
//! which fires once per created webview (main window and every runtime
//! window alike). On non-Windows platforms this module is a no-op: those
//! webviews either expose `text/uri-list` directly (Linux) or are explicitly
//! unsupported (macOS).

/// Event carrying `Vec<String>` paths for the webview the drop happened in.
/// Shared with `EXT_DROP_EVENT` in `src/lib/externalDrop.ts`.
#[cfg(windows)]
pub const EXT_DROP_EVENT: &str = "cb-external-drop";

/// Shared with `EXT_DROP_TOKEN` in `src/lib/externalDropBridge.ts`.
#[cfg(windows)]
const EXT_DROP_TOKEN: &str = "__CB_EXT_DROP__";

/// Registers the plugin; add it on the tauri `Builder`.
pub fn init() -> tauri::plugin::TauriPlugin<tauri::Wry> {
    tauri::plugin::Builder::<tauri::Wry>::new("chess-browser-ext-drop")
        .on_webview_ready(|webview| {
            #[cfg(windows)]
            if let Err(error) = imp::attach(&webview) {
                eprintln!("[ext-drop] failed to attach handler: {error}");
            }
            #[cfg(not(windows))]
            let _ = webview;
        })
        .build()
}

#[cfg(windows)]
mod imp {
    use super::{EXT_DROP_EVENT, EXT_DROP_TOKEN};
    use tauri::{EventTarget, Emitter, Webview};
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        ICoreWebView2Controller, ICoreWebView2File,
        ICoreWebView2WebMessageReceivedEventArgs,
        ICoreWebView2WebMessageReceivedEventArgs2,
    };
    use webview2_com::{WebMessageReceivedEventHandler, take_pwstr};
    use windows::core::{Interface, PWSTR};

    pub fn attach(webview: &Webview<tauri::Wry>) -> tauri::Result<()> {
        let handle = webview.clone();
        webview.with_webview(move |platform| {
            if let Err(error) = unsafe { attach_on_main_thread(platform, &handle) } {
                eprintln!("[ext-drop] handler setup failed: {error}");
            }
        })
    }

    /// Runs on the main thread via [`Webview::with_webview`].
    unsafe fn attach_on_main_thread(
        platform: tauri::webview::PlatformWebview,
        webview: &Webview<tauri::Wry>,
    ) -> windows::core::Result<()> {
        let controller: ICoreWebView2Controller = platform.controller();
        let core = controller.CoreWebView2()?;
        let webview = webview.clone();
        let mut token: i64 = 0;
        core.add_WebMessageReceived(
            &WebMessageReceivedEventHandler::create(Box::new(
                move |_, args: Option<ICoreWebView2WebMessageReceivedEventArgs>| {
                    let Some(args) = args else {
                        return Ok(());
                    };
                    let message = {
                        let mut message = PWSTR::null();
                        args.TryGetWebMessageAsString(&mut message)?;
                        take_pwstr(message)
                    };
                    if message != EXT_DROP_TOKEN {
                        return Ok(());
                    }
                    let paths = extract_paths(&args).unwrap_or_default();
                    if paths.is_empty() {
                        return Ok(());
                    }
                    // Deliver only to the webview the drop happened in.
                    let _ = webview.emit_to(
                        EventTarget::WebviewWindow {
                            label: webview.label().to_string(),
                        },
                        EXT_DROP_EVENT,
                        paths,
                    );
                    Ok(())
                },
            )),
            &mut token,
        )?;
        Ok(())
    }

    /// Pulls the native paths out of the posted `File` objects. Anything
    /// that is not a file object (or exposes no path) is skipped.
    unsafe fn extract_paths(
        args: &ICoreWebView2WebMessageReceivedEventArgs,
    ) -> windows::core::Result<Vec<String>> {
        let args2: ICoreWebView2WebMessageReceivedEventArgs2 = args.cast()?;
        let objects = args2.AdditionalObjects()?;
        let mut count = 0u32;
        objects.Count(&mut count)?;
        let mut paths = Vec::with_capacity(count as usize);
        for index in 0..count {
            let Ok(value) = objects.GetValueAtIndex(index) else {
                continue;
            };
            let Ok(file) = value.cast::<ICoreWebView2File>() else {
                continue;
            };
            let mut path = PWSTR::null();
            if file.Path(&mut path).is_err() {
                continue;
            }
            paths.push(take_pwstr(path));
        }
        Ok(paths)
    }
}
