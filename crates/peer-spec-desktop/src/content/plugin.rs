//! The extension protocol (SPEC-022, design "Host"): serves the files of an active extension to
//! its viewer frame at `<plugin origin>/<plugin id>/<path segments>`, every segment
//! percent-encoded. The interface shows the viewer in an iframe with `sandbox="allow-scripts"`
//! (an opaque origin), so the frame's own script and style requests arrive without credentials as
//! cross-origin `no-cors` loads; classic scripts and stylesheets need no CORS answer.
//!
//! The host only parses the URL; the core's `plugin_asset` checks the id and path grammar again,
//! serves only an enabled extension without a problem, and reads only inside its folder. Like the
//! other content protocols it answers application windows only
//! ([`crate::app_windows::is_application_window`]); a request from a frame is attributed to the
//! window that holds the frame.

use std::borrow::Cow;

use peer_spec_core::{
    Cancellation, Lane, PluginAsset, WorkbenchError, WorkbenchFailure, execution,
};
use tauri::http::{Method, Request, Response, StatusCode};
use tauri::{Manager as _, Runtime, UriSchemeContext, UriSchemeResponder, Url};

use super::origins;
use super::url::{decoded_segment, is_plain_url_of};
use crate::app_windows::is_application_window;
use crate::state::LaunchedWorkbench;

/// Scheme of the extension protocol.
pub(crate) const PLUGIN_SCHEME: &str = "peerspec-plugin";

/// The viewer frame's policy (design "Host"): scripts, styles, images and fonts of the extension
/// origin only, inline styles and `data:` images, and no connections, forms or base URL.
/// `default-src 'none'` also refuses frames, objects and workers.
pub(crate) fn plugin_security_policy() -> String {
    let origin = origins::PLUGIN;
    format!(
        "default-src 'none'; script-src {origin}; style-src {origin} 'unsafe-inline'; \
         img-src {origin} data:; font-src {origin}; connect-src 'none'; base-uri 'none'; \
         form-action 'none'"
    )
}

/// One file request from an extension's viewer frame.
#[derive(Debug, PartialEq, Eq)]
struct PluginRequest {
    plugin_id: String,
    /// Path inside the extension's folder, segments joined by `/`.
    path: String,
}

impl PluginRequest {
    /// Parses `url` for the extension origin `origin`; `None` for any URL that is not exactly
    /// `<origin>/<id>/<path>` without a query.
    fn parse(url: &Url, origin: &str) -> Option<Self> {
        if !is_plain_url_of(url, origin) || url.query().is_some() {
            return None;
        }
        // The segments are still percent-encoded, so an encoded slash cannot add a separator.
        let mut segments = url.path_segments()?.map(decoded_segment);
        let plugin_id = segments.next()??;
        let path = segments.collect::<Option<Vec<_>>>()?;
        if path.is_empty() {
            return None;
        }
        Some(Self {
            plugin_id,
            path: path.join("/"),
        })
    }
}

/// Admits an extension HTML document to WebKit's subframe navigation guard. Asset serving still
/// checks that the extension is active and the file belongs to its installed package.
#[cfg(target_os = "macos")]
pub(crate) fn is_plugin_viewer_navigation(url: &Url) -> bool {
    PluginRequest::parse(url, origins::PLUGIN)
        .is_some_and(|request| request.path.to_ascii_lowercase().ends_with(".html"))
}

/// The extension protocol: GET of one file of an active extension, read by the core on the
/// interactive lane.
pub(crate) fn serve_plugin<R: Runtime>(
    context: UriSchemeContext<'_, R>,
    request: Request<Vec<u8>>,
    responder: UriSchemeResponder,
) {
    if !is_application_window(context.webview_label()) {
        return responder.respond(refusal(
            StatusCode::FORBIDDEN,
            "Only application windows show extensions.",
        ));
    }
    if request.method() != Method::GET {
        return responder.respond(refusal(
            StatusCode::METHOD_NOT_ALLOWED,
            "Only GET is served.",
        ));
    }
    let Some(PluginRequest { plugin_id, path }) = Url::parse(&request.uri().to_string())
        .ok()
        .and_then(|url| PluginRequest::parse(&url, origins::PLUGIN))
    else {
        return responder.respond(refusal(
            StatusCode::NOT_FOUND,
            "No extension file has this address.",
        ));
    };
    let workbench = match context
        .app_handle()
        .state::<LaunchedWorkbench>()
        .workbench()
    {
        Ok(workbench) => workbench.clone(),
        Err(failure) => {
            return responder.respond(refusal(StatusCode::SERVICE_UNAVAILABLE, &failure.message));
        }
    };
    tauri::async_runtime::spawn(async move {
        let read = execution::submit(Lane::Interactive, Cancellation::new(), move |_| {
            workbench.plugin_asset(&plugin_id, &path)
        })
        .await;
        responder.respond(asset_response(read));
    });
}

fn asset_response(read: Result<PluginAsset, WorkbenchError>) -> Response<Cow<'static, [u8]>> {
    match read {
        Ok(PluginAsset {
            bytes,
            mime,
            allows_local_workers,
        }) => {
            let mut policy = plugin_security_policy();
            if allows_local_workers {
                // A local parser can be terminated on timeout. The worker inherits the parent's
                // no-network policy. Other entries keep the narrower default policy.
                policy.push_str("; worker-src blob:");
            }
            super::response_under(
                &policy,
                StatusCode::OK,
                &content_type(&mime),
                Cow::Owned(bytes),
            )
        }
        Err(error @ WorkbenchError::NotFound(_)) => refusal(
            StatusCode::NOT_FOUND,
            &WorkbenchFailure::from(&error).message,
        ),
        Err(error) => refusal(
            StatusCode::INTERNAL_SERVER_ERROR,
            &WorkbenchFailure::from(&error).message,
        ),
    }
}

/// `mime` with `charset=utf-8` for the text types the core names.
fn content_type(mime: &str) -> String {
    if mime.starts_with("text/") || mime == "application/json" || mime == "image/svg+xml" {
        format!("{mime}; charset=utf-8")
    } else {
        mime.to_owned()
    }
}

fn refusal(status: StatusCode, reason: &str) -> Response<Cow<'static, [u8]>> {
    super::refusal_under(&plugin_security_policy(), status, reason)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tauri::http::header;

    const ORIGIN: &str = "http://peerspec-plugin.localhost";

    fn parse(text: &str) -> Option<PluginRequest> {
        PluginRequest::parse(&Url::parse(text).expect("test URL"), ORIGIN)
    }

    #[test]
    fn a_well_formed_url_names_the_extension_and_its_file() {
        assert_eq!(
            parse(&format!("{ORIGIN}/hello-viewer/index.html")),
            Some(PluginRequest {
                plugin_id: "hello-viewer".into(),
                path: "index.html".into(),
            })
        );
        assert_eq!(
            parse(&format!("{ORIGIN}/hello%2Dviewer/assets/my%20font.woff2")),
            Some(PluginRequest {
                plugin_id: "hello-viewer".into(),
                path: "assets/my font.woff2".into(),
            })
        );
    }

    #[test]
    fn urls_outside_the_grammar_are_refused() {
        for refused in [
            // Another origin, a port, credentials, a fragment or a query.
            "http://peerspec-renderer.localhost/hello/index.html".to_owned(),
            "http://peerspec-plugin.localhost:8080/hello/index.html".to_owned(),
            "http://user@peerspec-plugin.localhost/hello/index.html".to_owned(),
            format!("{ORIGIN}/hello/index.html#x"),
            format!("{ORIGIN}/hello/index.html?x=1"),
            // No id or no path after it.
            format!("{ORIGIN}/"),
            format!("{ORIGIN}/hello"),
            format!("{ORIGIN}/hello/"),
            format!("{ORIGIN}//index.html"),
            // Traversal and separators hidden in an encoded segment.
            format!("{ORIGIN}/hello/..%2Fother%2Findex.html"),
            format!("{ORIGIN}/hello%2F..%2Fother/index.html"),
            format!("{ORIGIN}/hello/a%00.js"),
            format!("{ORIGIN}/hello/a//b.js"),
        ] {
            assert_eq!(parse(&refused), None, "{refused}");
        }
        // An encoded backslash stays inside its segment; the core's path grammar refuses it.
        assert_eq!(
            parse(&format!("{ORIGIN}/hello/a%5C..%5Cb.js")).map(|request| request.path),
            Some("a\\..\\b.js".into())
        );
    }

    /// Dot segments, plain or encoded, are resolved when the URL is parsed (as a browser does
    /// before the request leaves the frame), so a request names only the folder the URL ends in.
    #[test]
    fn dot_segments_are_resolved_before_parsing() {
        for url in [
            format!("{ORIGIN}/hello/../other/index.html"),
            format!("{ORIGIN}/hello/%2E%2E/other/index.html"),
        ] {
            assert_eq!(
                parse(&url),
                Some(PluginRequest {
                    plugin_id: "other".into(),
                    path: "index.html".into(),
                }),
                "{url}"
            );
        }
    }

    #[test]
    fn the_viewer_policy_names_only_the_extension_origin() {
        let policy = plugin_security_policy();
        let directive = |name: &str| {
            policy
                .split("; ")
                .find_map(|part| part.strip_prefix(&format!("{name} ")))
                .unwrap_or_else(|| panic!("{policy} has no {name}"))
                .to_owned()
        };
        let origin = origins::PLUGIN;
        assert_eq!(directive("default-src"), "'none'");
        assert_eq!(directive("script-src"), origin);
        assert_eq!(directive("style-src"), format!("{origin} 'unsafe-inline'"));
        assert_eq!(directive("img-src"), format!("{origin} data:"));
        assert_eq!(directive("font-src"), origin);
        assert_eq!(directive("connect-src"), "'none'");
        assert_eq!(directive("base-uri"), "'none'");
        assert_eq!(directive("form-action"), "'none'");
        assert!(!policy.contains("'self'") && !policy.contains("unsafe-eval"));
        #[cfg(any(target_os = "windows", target_os = "linux"))]
        assert_eq!(origin, ORIGIN);
        #[cfg(target_os = "macos")]
        assert_eq!(origin, "peerspec-plugin://localhost");
    }

    #[test]
    fn a_file_is_served_unsniffed_uncached_with_its_charset() {
        let page = asset_response(Ok(PluginAsset {
            allows_local_workers: false,
            bytes: b"<p>hi</p>".to_vec(),
            mime: "text/html".into(),
        }));
        assert_eq!(page.status(), StatusCode::OK);
        let headers = page.headers();
        assert_eq!(headers[header::CONTENT_TYPE], "text/html; charset=utf-8");
        assert_eq!(headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
        assert_eq!(
            headers["Permissions-Policy"],
            "microphone=(), on-device-speech-recognition=()"
        );
        assert_eq!(headers[header::CACHE_CONTROL], "no-store");
        assert_eq!(
            headers[header::CONTENT_SECURITY_POLICY],
            plugin_security_policy().as_str()
        );
        let image = asset_response(Ok(PluginAsset {
            allows_local_workers: false,
            bytes: vec![1],
            mime: "image/png".into(),
        }));
        assert_eq!(image.headers()[header::CONTENT_TYPE], "image/png");
    }

    #[test]
    fn only_authorized_entries_can_use_local_parsing_workers() {
        let response = asset_response(Ok(PluginAsset {
            allows_local_workers: true,
            bytes: vec![],
            mime: "text/html".into(),
        }));
        assert_eq!(
            response.headers()[header::CONTENT_SECURITY_POLICY],
            format!("{}; worker-src blob:", plugin_security_policy())
        );
        assert!(!plugin_security_policy().contains("blob:"));
    }

    #[test]
    fn a_file_of_no_active_extension_is_not_found() {
        let missing = asset_response(Err(WorkbenchError::NotFound("none".into())));
        assert_eq!(missing.status(), StatusCode::NOT_FOUND);
        assert_eq!(missing.headers()[header::CACHE_CONTROL], "no-store");
        let failed = asset_response(Err(WorkbenchError::Io("disk".into())));
        assert_eq!(failed.status(), StatusCode::INTERNAL_SERVER_ERROR);
    }
}
