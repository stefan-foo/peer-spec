//! The design protocol (SPEC-024 design §4, ADR-005): serves designs into their own sandboxed
//! frames, separate from the shared renderer's protocol and policy.
//!
//! The interface registers a view with the core (`register_design_view`) and loads the URL it
//! returns into `<iframe sandbox="allow-scripts">`, or an iframe with an empty `sandbox` when the
//! view runs no scripts (an untrusted project, D24). Every request names its view in its first
//! path segment; the core answers it from that view alone ([`Workbench::design_resource`]): the
//! design's served copy, another file of the view's root, the probe, or 204 No Content for a
//! navigation that must not commit. This module only maps those answers to HTTP: each response
//! carries the core's per-response policy for this engine's design origin
//! ([`design_content_security_policy`], REQ-173.2), `nosniff`, `no-store` and no referrer. The
//! probe (`renderer/design/probe.js`) is compiled in and served with the generated design
//! protocol (`renderer/design/protocol.json`), so it cannot drift from the core's message list.
//!
//! The protocol answers application windows only, and the core answers a view only to the window
//! that registered it.

use std::borrow::Cow;
use std::sync::Arc;

use peer_spec_core::{
    Cancellation, DesignBody, DesignRefusal, DesignRefusalStatus, DesignServed, Lane, Workbench,
    WorkbenchFailure, design_content_security_policy, design_protocol, execution,
};
use tauri::http::{Method, Request, Response, StatusCode, header};
use tauri::{Manager as _, Runtime, UriSchemeContext, UriSchemeResponder};

use super::origins;
#[cfg(target_os = "macos")]
use super::url::{decoded_segment, is_plain_url_of};
use crate::app_windows::is_application_window;
use crate::state::LaunchedWorkbench;

/// Scheme of the design protocol.
pub(crate) const DESIGN_SCHEME: &str = "peerspec-design";

/// Admits design documents to WebKit's navigation guard. The core still checks the view's
/// window, identity, path and revision before serving any content.
#[cfg(target_os = "macos")]
pub(crate) fn is_design_navigation(url: &tauri::Url) -> bool {
    let mut without_fragment = url.clone();
    without_fragment.set_fragment(None);
    if !is_plain_url_of(&without_fragment, &origins::of_scheme(DESIGN_SCHEME))
        || url.query().is_some()
    {
        return false;
    }
    let Some(segments) = url
        .path_segments()
        .and_then(|segments| segments.map(decoded_segment).collect::<Option<Vec<_>>>())
    else {
        return false;
    };
    segments.len() >= 2
        && segments.last().is_some_and(|name| {
            name.rsplit_once('.').is_some_and(|(_, extension)| {
                extension.eq_ignore_ascii_case("html") || extension.eq_ignore_ascii_case("htm")
            })
        })
}

const HTML: &str = "text/html; charset=utf-8";
const JAVASCRIPT: &str = "text/javascript; charset=utf-8";

/// The probe's source: a function expression the host calls with the design protocol.
const PROBE_SOURCE: &str = include_str!("../../../../renderer/design/probe.js");

/// The probe as served: [`PROBE_SOURCE`] called with the generated protocol document, so the
/// probe holds the protocol in a closure the design's scripts cannot reach.
fn probe_script() -> String {
    format!(
        "{}({});\n",
        PROBE_SOURCE.trim_end().trim_end_matches(';'),
        design_protocol::document().trim_end()
    )
}

/// One design protocol response with the headers every answer carries.
fn response(
    status: StatusCode,
    scripts: bool,
    content_type: &str,
    body: Cow<'static, [u8]>,
) -> Response<Cow<'static, [u8]>> {
    Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, content_type)
        .header(
            header::CONTENT_SECURITY_POLICY,
            design_content_security_policy(&origins::of_scheme(DESIGN_SCHEME), scripts),
        )
        .header("Permissions-Policy", super::CONTENT_PERMISSIONS_POLICY)
        .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
        .header(header::CACHE_CONTROL, "no-store")
        .header(header::REFERRER_POLICY, "no-referrer")
        .body(body)
        .expect("static headers are valid")
}

fn refusal(status: StatusCode, reason: &str) -> Response<Cow<'static, [u8]>> {
    response(
        status,
        false,
        "text/plain; charset=utf-8",
        Cow::Owned(reason.as_bytes().to_vec()),
    )
}

/// The HTTP answer for the core's answer to one request.
fn answer(served: Result<DesignServed, DesignRefusal>) -> Response<Cow<'static, [u8]>> {
    match served {
        Ok(DesignServed { scripts, body }) => match body {
            DesignBody::Document(document) => response(
                StatusCode::OK,
                scripts,
                HTML,
                Cow::Owned(document.into_bytes()),
            ),
            DesignBody::File { bytes, media_type } => {
                response(StatusCode::OK, scripts, media_type, Cow::Owned(bytes))
            }
            DesignBody::Probe => response(
                StatusCode::OK,
                scripts,
                JAVASCRIPT,
                Cow::Owned(probe_script().into_bytes()),
            ),
            DesignBody::NoContent => response(
                StatusCode::NO_CONTENT,
                scripts,
                "text/plain; charset=utf-8",
                Cow::Borrowed(&[]),
            ),
        },
        Err(DesignRefusal { status, reason }) => refusal(
            match status {
                DesignRefusalStatus::BadRequest => StatusCode::BAD_REQUEST,
                DesignRefusalStatus::Forbidden => StatusCode::FORBIDDEN,
                DesignRefusalStatus::NotFound => StatusCode::NOT_FOUND,
                DesignRefusalStatus::Conflict => StatusCode::CONFLICT,
                DesignRefusalStatus::TooLarge => StatusCode::PAYLOAD_TOO_LARGE,
                DesignRefusalStatus::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
            },
            &reason,
        ),
    }
}

/// The design protocol: GET of one file of a registered view, read by the core on the
/// interactive lane.
pub(crate) fn serve_design<R: Runtime>(
    context: UriSchemeContext<'_, R>,
    request: Request<Vec<u8>>,
    responder: UriSchemeResponder,
) {
    let window = context.webview_label().to_owned();
    if !is_application_window(&window) {
        return responder.respond(refusal(
            StatusCode::FORBIDDEN,
            "Only application windows show designs.",
        ));
    }
    if request.method() != Method::GET {
        return responder.respond(refusal(
            StatusCode::METHOD_NOT_ALLOWED,
            "Only GET is served.",
        ));
    }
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
    let path = request.uri().path().to_owned();
    let destination = request
        .headers()
        .get("sec-fetch-dest")
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);
    tauri::async_runtime::spawn(async move {
        responder.respond(design_file(workbench, window, path, destination).await);
    });
}

async fn design_file(
    workbench: Arc<Workbench>,
    window: String,
    path: String,
    destination: Option<String>,
) -> Response<Cow<'static, [u8]>> {
    let served = execution::submit(
        Lane::Interactive,
        Cancellation::new(),
        move |cancellation| {
            Ok(workbench.design_resource(&window, &path, destination.as_deref(), &cancellation))
        },
    )
    .await;
    match served {
        Ok(served) => answer(served),
        Err(error) => refusal(
            StatusCode::SERVICE_UNAVAILABLE,
            &WorkbenchFailure::from(&error).message,
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn directive(response: &Response<Cow<'static, [u8]>>, name: &str) -> String {
        let policy = response.headers()[header::CONTENT_SECURITY_POLICY]
            .to_str()
            .expect("an ASCII policy");
        policy
            .split("; ")
            .find_map(|part| part.strip_prefix(&format!("{name} ")))
            .unwrap_or_else(|| panic!("{policy} has no {name}"))
            .to_owned()
    }

    /// The policy names this engine's design origin explicitly (`'self'` differs between engines
    /// for opaque frames) and allows scripts only for a view that runs them.
    #[test]
    fn every_answer_carries_the_policy_for_this_engines_design_origin() {
        #[cfg(any(target_os = "windows", target_os = "linux"))]
        let origin = "http://peerspec-design.localhost";
        #[cfg(target_os = "macos")]
        let origin = "peerspec-design://localhost";
        assert_eq!(origins::of_scheme(DESIGN_SCHEME), origin);

        let document = answer(Ok(DesignServed {
            scripts: true,
            body: DesignBody::Document("<p>Pay</p>".into()),
        }));
        assert_eq!(document.status(), StatusCode::OK);
        assert_eq!(document.headers()[header::CONTENT_TYPE], HTML);
        assert_eq!(
            document.headers()["Permissions-Policy"],
            "microphone=(), on-device-speech-recognition=()"
        );
        assert_eq!(
            directive(&document, "script-src"),
            format!(
                "{origin} 'unsafe-inline' 'unsafe-eval' https://cdnjs.cloudflare.com https://cdn.jsdelivr.net https://unpkg.com"
            )
        );
        assert_eq!(
            directive(&document, "img-src"),
            format!("{origin} data: blob:")
        );
        assert_eq!(directive(&document, "connect-src"), "'none'");
        assert_eq!(
            document.headers()[header::X_CONTENT_TYPE_OPTIONS],
            "nosniff"
        );
        assert_eq!(document.headers()[header::CACHE_CONTROL], "no-store");
        assert_eq!(document.headers()[header::REFERRER_POLICY], "no-referrer");

        let untrusted = answer(Ok(DesignServed {
            scripts: false,
            body: DesignBody::Document("<p>Pay</p>".into()),
        }));
        assert_eq!(directive(&untrusted, "script-src"), "'none'");
        let refused = answer(Err(DesignRefusal {
            status: DesignRefusalStatus::Forbidden,
            reason: "no".into(),
        }));
        assert_eq!(refused.status(), StatusCode::FORBIDDEN);
        assert_eq!(directive(&refused, "script-src"), "'none'");
    }

    /// The core answers a navigation to another HTML file with no content, which the engines do
    /// not commit (REQ-173.4); the host sends exactly that, with an empty body.
    #[test]
    fn a_navigation_answer_is_204_with_no_body() {
        let navigation = answer(Ok(DesignServed {
            scripts: true,
            body: DesignBody::NoContent,
        }));
        assert_eq!(navigation.status(), StatusCode::NO_CONTENT);
        assert!(navigation.body().is_empty());
    }

    #[test]
    fn refusals_map_to_their_status_and_files_keep_the_cores_media_type() {
        for (status, expected) in [
            (DesignRefusalStatus::BadRequest, StatusCode::BAD_REQUEST),
            (DesignRefusalStatus::NotFound, StatusCode::NOT_FOUND),
            (DesignRefusalStatus::Conflict, StatusCode::CONFLICT),
            (DesignRefusalStatus::TooLarge, StatusCode::PAYLOAD_TOO_LARGE),
            (
                DesignRefusalStatus::Unavailable,
                StatusCode::SERVICE_UNAVAILABLE,
            ),
        ] {
            let refused = answer(Err(DesignRefusal {
                status,
                reason: "reason".into(),
            }));
            assert_eq!(refused.status(), expected);
            assert_eq!(refused.body().as_ref(), b"reason");
        }
        let file = answer(Ok(DesignServed {
            scripts: true,
            body: DesignBody::File {
                bytes: vec![1, 2],
                media_type: "font/woff2",
            },
        }));
        assert_eq!(file.headers()[header::CONTENT_TYPE], "font/woff2");
        assert_eq!(file.body().as_ref(), [1, 2]);
    }

    /// The probe is a function expression called with the protocol document, so its protocol
    /// stays in a closure.
    #[test]
    fn the_probe_is_served_with_the_generated_protocol() {
        let probe = answer(Ok(DesignServed {
            scripts: true,
            body: DesignBody::Probe,
        }));
        assert_eq!(probe.headers()[header::CONTENT_TYPE], JAVASCRIPT);
        let script = String::from_utf8(probe.body().to_vec()).expect("UTF-8");
        assert!(PROBE_SOURCE.trim_start().starts_with("(function"));
        assert!(script.ends_with(&format!("({});\n", design_protocol::document().trim_end())));
        assert_eq!(
            include_str!("../../../../renderer/design/protocol.json"),
            design_protocol::document()
        );
    }
}
