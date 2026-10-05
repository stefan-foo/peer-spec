//! Application windows and their labels. Capabilities (`capabilities/main.json`) grant commands
//! by label, so every application window is created here with a label they name: the main window
//! and detached discussion windows (`discussion-<id>`, T2.7). The content frame (T2.4) is not a
//! window and is never named.
//!
//! Application windows show the packaged interface only: navigation away from the application
//! origin is cancelled and pop-up windows are denied, because CEF otherwise allows both.

use tauri::webview::NewWindowResponse;
use tauri::{App, Url, WebviewUrl, WebviewWindowBuilder};

/// Label of the main window.
pub(crate) const MAIN: &str = "main";

/// Creates the main window showing the packaged interface.
pub(crate) fn create_main(app: &App) -> tauri::Result<()> {
    let development_server = tauri::is_dev()
        .then(|| app.config().build.dev_url.clone())
        .flatten();
    WebviewWindowBuilder::new(app, MAIN, WebviewUrl::App("index.html".into()))
        .title("Peer Spec")
        .inner_size(1200.0, 800.0)
        .min_inner_size(720.0, 480.0)
        .on_navigation(move |url| is_application_origin(url, development_server.as_ref()))
        .on_new_window(|_, _| NewWindowResponse::Deny)
        .build()?;
    Ok(())
}

/// Whether `url` is served by the application: Tauri's packaged-asset origin (`tauri://localhost`,
/// or `http(s)://tauri.localhost` on Windows) or, in development builds, the development server.
fn is_application_origin(url: &Url, development_server: Option<&Url>) -> bool {
    let packaged = match url.scheme() {
        "tauri" => url.host_str() == Some("localhost"),
        "http" | "https" => url.host_str() == Some("tauri.localhost"),
        _ => false,
    };
    packaged || development_server.is_some_and(|server| server.origin() == url.origin())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(text: &str) -> Url {
        Url::parse(text).expect("test URL is valid")
    }

    #[test]
    fn packaged_origins_are_application_origins() {
        for allowed in [
            "tauri://localhost/index.html",
            "http://tauri.localhost/index.html",
            "https://tauri.localhost/",
        ] {
            assert!(is_application_origin(&url(allowed), None), "{allowed}");
        }
    }

    #[test]
    fn other_origins_are_refused() {
        for refused in [
            "https://example.com/",
            "http://tauri.localhost.example.com/",
            "http://127.0.0.1:5173/",
            "file:///C:/Windows/win.ini",
            "about:blank",
        ] {
            assert!(!is_application_origin(&url(refused), None), "{refused}");
        }
    }

    #[test]
    fn the_development_server_is_allowed_only_when_given() {
        let server = url("http://127.0.0.1:5173");
        assert!(is_application_origin(
            &url("http://127.0.0.1:5173/src/main.tsx"),
            Some(&server)
        ));
        assert!(!is_application_origin(
            &url("http://127.0.0.1:5174/"),
            Some(&server)
        ));
    }
}
