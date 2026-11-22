//! The content surface (SPEC-008 T2.4, design §7.3): the protocols that serve the shared renderer
//! and specification images to the sandboxed content frame.
//!
//! The interface shows the renderer in an iframe with `sandbox="allow-scripts"` (an opaque origin)
//! loaded from the renderer protocol, never `srcdoc`. Every renderer response carries
//! [`content_security_policy`], which names explicit origins because `'self'` differs between
//! engines for opaque-origin frames. The renderer's files are compiled into the executable, so the
//! frame runs packaged scripts only. Images come from the asset protocol, which reads them through
//! the core's `read_asset` and serves them only when their content still has the revision the
//! document was rendered against; their bytes are never JSON-encoded.
//!
//! The frame has no Tauri bridge: Tauri's scripts run in the main frame only, the window's drag
//! and drop script is off (`app_windows`), and the frame's CSP allows no connections. CEF installs
//! `window.ipc` in every frame, but a message through it needs the invoke key of the main frame's
//! bridge and the Isolation pattern's launch key, and the application capability admits only the
//! application origin (D24, D37). Messages between the frame and the interface use the `frame`
//! envelopes of `renderer/protocol.json`; the interface checks their source window and passes each
//! to `check_frame_message` (`commands::content`), which validates it in the core.
//!
//! Designs (SPEC-024) have a third protocol of their own, [`design`], with its own origin, policy
//! and messages, so the renderer's packaged-scripts-only frame is unaffected (ADR-005). Extension
//! viewers are served the same way from their own protocol ([`plugin`], SPEC-022).
//!
//! All protocols answer application windows only ([`crate::app_windows::is_application_window`]).

mod asset_url;
mod design;
mod plugin;
mod url;

use std::borrow::Cow;
use std::sync::Arc;

use peer_spec_core::attachments::AttachmentObject;
use peer_spec_core::{
    Cancellation, Lane, Workbench, WorkbenchError, WorkbenchFailure, execution, renderer_protocol,
};
use tauri::http::{HeaderValue, Method, Request, Response, StatusCode, header};
use tauri::{Manager as _, Runtime, UriSchemeContext, UriSchemeResponder, Url};

use crate::app_windows::is_application_window;
use crate::state::LaunchedWorkbench;
use asset_url::{
    AssetRequest, AssetRoute, AttachmentRequest, CANVAS_PICTURE_ROUTE, CanvasPictureRequest,
};
#[cfg(target_os = "macos")]
pub(crate) use design::is_design_navigation;
pub(crate) use design::{DESIGN_SCHEME, serve_design};
#[cfg(target_os = "macos")]
pub(crate) use plugin::is_plugin_viewer_navigation;
pub(crate) use plugin::{PLUGIN_SCHEME, serve_plugin};

/// Browser features reserved for the trusted composer, including when content is printed in its own window.
const CONTENT_PERMISSIONS_POLICY: &str = "microphone=(), on-device-speech-recognition=()";

/// Scheme of the renderer protocol.
pub(crate) const RENDERER_SCHEME: &str = "peerspec-renderer";
/// Scheme of the asset protocol.
pub(crate) const ASSET_SCHEME: &str = "peerspec-asset";

/// The origins the runtime gives the content schemes (Tauri's custom-scheme URL format): CEF
/// serves a custom scheme as `http://<scheme>.localhost` (D29, recorded by P5), the system WebKit
/// on macOS as `<scheme>://localhost`. `tauri.conf.json` names both renderer, both design and both
/// extension origins for the window's frames.
#[cfg(any(target_os = "windows", target_os = "linux"))]
mod origins {
    pub(crate) const RENDERER: &str = "http://peerspec-renderer.localhost";
    pub(crate) const ASSET: &str = "http://peerspec-asset.localhost";
    pub(crate) const PLUGIN: &str = "http://peerspec-plugin.localhost";

    /// The origin of any custom scheme, in the same format.
    pub(crate) fn of_scheme(scheme: &str) -> String {
        format!("http://{scheme}.localhost")
    }
}
#[cfg(target_os = "macos")]
mod origins {
    pub(crate) const RENDERER: &str = "peerspec-renderer://localhost";
    pub(crate) const ASSET: &str = "peerspec-asset://localhost";
    pub(crate) const PLUGIN: &str = "peerspec-plugin://localhost";

    /// The origin of any custom scheme, in the same format.
    pub(crate) fn of_scheme(scheme: &str) -> String {
        format!("{scheme}://localhost")
    }
}

/// The origin this engine gives the custom scheme `scheme`.
pub(crate) fn origin_of(scheme: &str) -> String {
    origins::of_scheme(scheme)
}

/// Completes the application windows' `frame-src` (D24): `tauri.conf.json` names the renderer,
/// design and extension origins, and this adds the Isolation pattern's frame, whose scheme Tauri
/// generates per build.
/// Tauri adds that origin to `default-src` only, which an explicit `frame-src` overrides for
/// frames, so without this the isolation frame, and with it every IPC message, is refused.
///
/// # Panics
///
/// Panics when a configured policy is not a directive map with a `frame-src`: the packaged
/// configuration is wrong, and the window must not start with a policy this did not complete.
pub(crate) fn permit_isolation_frame<R: Runtime>(context: &mut tauri::Context<R>) {
    let tauri::Pattern::Isolation { schema, .. } = context.pattern() else {
        return;
    };
    let isolation = origins::of_scheme(schema);
    let security = &mut context.config_mut().app.security;
    for policy in [security.csp.as_mut(), security.dev_csp.as_mut()] {
        add_frame_source(policy, &isolation);
    }
}

fn add_frame_source(policy: Option<&mut tauri::utils::config::Csp>, source: &str) {
    match policy {
        Some(tauri::utils::config::Csp::DirectiveMap(directives)) => directives
            .get_mut("frame-src")
            .expect("tauri.conf.json declares frame-src for application windows")
            .push(source),
        _ => panic!("tauri.conf.json declares each window CSP as a directive map"),
    }
}

/// The content frame's policy (design §7.3, D24): packaged scripts, styles and fonts from the
/// renderer origin, inline styles for the renderer and Mermaid, images from the asset origin only,
/// and no connections, frames, forms or base URL.
pub(crate) fn content_security_policy() -> String {
    let renderer = origins::RENDERER;
    let asset = origins::ASSET;
    format!(
        "default-src 'none'; script-src {renderer}; style-src {renderer} 'unsafe-inline'; \
         font-src {renderer}; img-src {asset}; connect-src 'none'; frame-src 'none'; \
         form-action 'none'; base-uri 'none'"
    )
}

/// One file the renderer protocol serves.
struct PackagedFile {
    path: &'static str,
    bytes: &'static [u8],
    content_type: &'static str,
}

const JAVASCRIPT: &str = "text/javascript; charset=utf-8";
const CSS: &str = "text/css; charset=utf-8";

macro_rules! packaged {
    ($path:literal, $source:literal, $content_type:expr) => {
        PackagedFile {
            path: $path,
            bytes: include_bytes!(concat!("../../../../", $source)),
            content_type: $content_type,
        }
    };
}

/// The renderer's files at the paths `renderer/hosts/tauri.html` references; the document itself
/// is served as `index.html`. Vendored libraries come from `vendor/renderer/vendor`.
const PACKAGED: &[PackagedFile] = &[
    packaged!(
        "index.html",
        "renderer/hosts/tauri.html",
        "text/html; charset=utf-8"
    ),
    packaged!("hosts/tauri.js", "renderer/hosts/tauri.js", JAVASCRIPT),
    packaged!("host-bridge.js", "renderer/host-bridge.js", JAVASCRIPT),
    packaged!(
        "diagram-viewport.js",
        "renderer/diagram-viewport.js",
        JAVASCRIPT
    ),
    packaged!("renderer.js", "renderer/renderer.js", JAVASCRIPT),
    packaged!("reader.css", "renderer/reader.css", CSS),
    packaged!(
        "vendor/dompurify.js",
        "vendor/renderer/vendor/dompurify.js",
        JAVASCRIPT
    ),
    packaged!(
        "vendor/highlight.swift.bundle.js",
        "vendor/renderer/vendor/highlight.swift.bundle.js",
        JAVASCRIPT
    ),
    packaged!(
        "vendor/mermaid.js",
        "vendor/renderer/vendor/mermaid.js",
        JAVASCRIPT
    ),
    packaged!(
        "vendor/highlight.css",
        "vendor/renderer/vendor/highlight.css",
        CSS
    ),
];

/// Served at this path: the protocol and the asset origin, generated from the core's protocol
/// definition so they cannot drift from it. It defines `window.peerSpecProtocol`.
const HOST_DEFINITIONS: &str = "host-definitions.js";

fn host_definitions() -> String {
    let asset_origin =
        serde_json::to_string(origins::ASSET).expect("a string always serializes to JSON");
    format!(
        "\"use strict\";\n\
         Object.defineProperty(window, \"peerSpecProtocol\", {{ value: Object.freeze({}) }});\n\
         Object.defineProperty(window, \"peerSpecTauriOrigins\", {{ value: Object.freeze({{ asset: {asset_origin} }}) }});\n",
        renderer_protocol::document().trim_end()
    )
}

/// A response of the content frame's protocols, under [`content_security_policy`].
fn response(
    status: StatusCode,
    content_type: &str,
    body: Cow<'static, [u8]>,
) -> Response<Cow<'static, [u8]>> {
    response_under(&content_security_policy(), status, content_type, body)
}

fn refusal(status: StatusCode, reason: &str) -> Response<Cow<'static, [u8]>> {
    refusal_under(&content_security_policy(), status, reason)
}

/// A content response under `policy`: never sniffed and never cached.
fn response_under(
    policy: &str,
    status: StatusCode,
    content_type: &str,
    body: Cow<'static, [u8]>,
) -> Response<Cow<'static, [u8]>> {
    Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, content_type)
        .header(header::CONTENT_SECURITY_POLICY, policy)
        .header("Permissions-Policy", CONTENT_PERMISSIONS_POLICY)
        .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
        .header(header::CACHE_CONTROL, "no-store")
        .body(body)
        .expect("static headers are valid")
}

/// A plain-text refusal under `policy`.
fn refusal_under(policy: &str, status: StatusCode, reason: &str) -> Response<Cow<'static, [u8]>> {
    response_under(
        policy,
        status,
        "text/plain; charset=utf-8",
        Cow::Owned(reason.as_bytes().to_vec()),
    )
}

/// The renderer protocol: GET of a packaged file or of the generated host definitions.
pub(crate) fn serve_renderer<R: Runtime>(
    context: UriSchemeContext<'_, R>,
    request: Request<Vec<u8>>,
) -> Response<Cow<'static, [u8]>> {
    if !is_application_window(context.webview_label()) {
        return refusal(
            StatusCode::FORBIDDEN,
            "Only application windows show content.",
        );
    }
    if request.method() != Method::GET {
        return refusal(StatusCode::METHOD_NOT_ALLOWED, "Only GET is served.");
    }
    renderer_file(request.uri().path())
}

fn renderer_file(path: &str) -> Response<Cow<'static, [u8]>> {
    let path = path.strip_prefix('/').unwrap_or(path);
    if path == HOST_DEFINITIONS {
        return response(
            StatusCode::OK,
            JAVASCRIPT,
            Cow::Owned(host_definitions().into_bytes()),
        );
    }
    match PACKAGED.iter().find(|file| file.path == path) {
        Some(file) => response(StatusCode::OK, file.content_type, Cow::Borrowed(file.bytes)),
        None => refusal(StatusCode::NOT_FOUND, "The renderer has no such file."),
    }
}

/// The asset protocol: GET of a specification image by the [`asset_url`] grammar, of a message
/// attachment by digest, or of a kept canvas picture by name. The core reads and verifies the file on the interactive lane; an image
/// whose content no longer has the requested revision is refused, never served in its place, and
/// an attachment is served only while a message or draft of this store references its digest.
pub(crate) fn serve_asset<R: Runtime>(
    context: UriSchemeContext<'_, R>,
    request: Request<Vec<u8>>,
    responder: UriSchemeResponder,
) {
    if !is_application_window(context.webview_label()) {
        return responder.respond(refusal(
            StatusCode::FORBIDDEN,
            "Only application windows show content.",
        ));
    }
    if request.method() != Method::GET {
        return responder.respond(refusal(
            StatusCode::METHOD_NOT_ALLOWED,
            "Only GET is served.",
        ));
    }
    let Some(route) = Url::parse(&request.uri().to_string())
        .ok()
        .and_then(|url| AssetRoute::parse(&url, origins::ASSET))
    else {
        return responder.respond(refusal(
            StatusCode::BAD_REQUEST,
            "The image URL is malformed.",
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
        responder.respond(match route {
            AssetRoute::Image(image) => specification_image(workbench, image).await,
            AssetRoute::Attachment(AttachmentRequest { digest }) => {
                attachment_response(read_attachment(workbench, digest).await)
            }
            AssetRoute::CanvasPicture(CanvasPictureRequest { name }) => {
                canvas_picture(workbench, name).await
            }
        });
    });
}

async fn specification_image(
    workbench: Arc<Workbench>,
    AssetRequest {
        specification_id,
        relative_path,
        revision,
    }: AssetRequest,
) -> Response<Cow<'static, [u8]>> {
    let read = execution::submit(
        Lane::Interactive,
        Cancellation::new(),
        move |cancellation| {
            workbench.read_asset_with_cancellation(&specification_id, &relative_path, &cancellation)
        },
    )
    .await;
    match read {
        Ok(data) if data.revision == revision => {
            response(StatusCode::OK, &data.mime_type, Cow::Owned(data.bytes))
        }
        Ok(_) => refusal(
            StatusCode::CONFLICT,
            "The image changed after this document was rendered.",
        ),
        Err(error) => refusal(
            StatusCode::NOT_FOUND,
            &WorkbenchFailure::from(&error).message,
        ),
    }
}

/// The URL of the kept canvas picture `name` on the asset origin (SPEC-024 design §20).
pub(crate) fn canvas_picture_url(name: &str) -> String {
    format!("{}/{CANVAS_PICTURE_ROUTE}/{name}", origins::ASSET)
}

/// A kept canvas picture, read from the core's cache folder. Its media type comes from its bytes;
/// a picture evicted since the interface learnt its name is not found (the screen then shows its
/// name and size until it is captured again).
async fn canvas_picture(workbench: Arc<Workbench>, name: String) -> Response<Cow<'static, [u8]>> {
    let read = execution::submit(Lane::Interactive, Cancellation::new(), move |_| {
        workbench.canvas_picture_bytes(&name)
    })
    .await;
    match read {
        Ok(bytes) => match peer_spec_core::attachments::image_header(&bytes) {
            Some((media_type @ ("image/png" | "image/jpeg"), _, _)) => {
                response(StatusCode::OK, media_type, Cow::Owned(bytes))
            }
            _ => refusal(StatusCode::NOT_FOUND, "The canvas picture is not an image."),
        },
        Err(error) => refusal(
            StatusCode::NOT_FOUND,
            &WorkbenchFailure::from(&error).message,
        ),
    }
}

/// The referenced attachment `digest` with its object stored. A guest fetches an object it does
/// not hold from the host, which can take seconds: that wait runs on a blocking thread of its own,
/// never on an interactive lane worker, which other reads need.
pub(crate) async fn attachment_object(
    workbench: &Arc<Workbench>,
    digest: &str,
) -> Result<AttachmentObject, WorkbenchError> {
    let (lookup, digest) = (Arc::clone(workbench), digest.to_owned());
    let (object, digest) = execution::submit(Lane::Interactive, Cancellation::new(), move |_| {
        lookup
            .referenced_attachment(&digest)
            .map(|object| (object, digest))
    })
    .await?;
    if object.path.is_file() {
        return Ok(object);
    }
    let fetching = Arc::clone(workbench);
    tauri::async_runtime::spawn_blocking(move || fetching.attachment_object(&digest))
        .await
        .map_err(|error| {
            WorkbenchError::Unavailable(format!("The attachment could not be loaded: {error}"))
        })?
}

/// The media type and bytes of the referenced attachment `digest`.
pub(crate) async fn read_attachment(
    workbench: Arc<Workbench>,
    digest: String,
) -> Result<(String, Vec<u8>), WorkbenchError> {
    let object = attachment_object(&workbench, &digest).await?;
    execution::submit(Lane::Interactive, Cancellation::new(), move |_| {
        let bytes = std::fs::read(&object.path).map_err(|error| match error.kind() {
            std::io::ErrorKind::NotFound => {
                WorkbenchError::NotFound("The attachment's file is missing from the store.".into())
            }
            _ => WorkbenchError::Io(format!("The attachment could not be read: {error}")),
        })?;
        Ok((object.media_type, bytes))
    })
    .await
}

/// The answer for a read attachment. The content is immutable (its URL names its digest), so it
/// may be cached for good; the media type is the one the core decided from the bytes, and the
/// browser may not second-guess it. Anything that is not an image is never shown inline.
fn attachment_response(
    read: Result<(String, Vec<u8>), WorkbenchError>,
) -> Response<Cow<'static, [u8]>> {
    match read {
        Ok((media_type, bytes)) => {
            let mut answer = response(StatusCode::OK, &media_type, Cow::Owned(bytes));
            let headers = answer.headers_mut();
            headers.insert(
                header::CACHE_CONTROL,
                HeaderValue::from_static("private, max-age=31536000, immutable"),
            );
            if !media_type.starts_with("image/") {
                headers.insert(
                    header::CONTENT_DISPOSITION,
                    HeaderValue::from_static("attachment"),
                );
            }
            answer
        }
        Err(WorkbenchError::NotFound(_) | WorkbenchError::InvalidInput(_)) => refusal(
            StatusCode::NOT_FOUND,
            "No message or draft has this attachment.",
        ),
        // The host did not answer in time or is not connected; asking again may work.
        Err(error @ WorkbenchError::Unavailable(_)) => refusal(
            StatusCode::SERVICE_UNAVAILABLE,
            &WorkbenchFailure::from(&error).message,
        ),
        Err(error) => refusal(
            StatusCode::INTERNAL_SERVER_ERROR,
            &WorkbenchFailure::from(&error).message,
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `renderer/hosts/tauri.html` loads the stylesheets, then the host's own two scripts, then the
    /// renderer's scripts in dependency order; and the protocol serves each of them.
    #[test]
    fn the_tauri_document_loads_served_resources_after_the_host_scripts() {
        fn references(html: &str) -> Vec<&str> {
            html.match_indices(" href=\"")
                .chain(html.match_indices(" src=\""))
                .map(|(index, attribute)| {
                    let start = index + attribute.len();
                    let end = start + html[start..].find('"').expect("a closing quote");
                    (start, &html[start..end])
                })
                .collect::<std::collections::BTreeMap<_, _>>()
                .into_values()
                .collect()
        }
        let tauri = references(include_str!("../../../../renderer/hosts/tauri.html"));
        assert_eq!(
            tauri,
            [
                "vendor/highlight.css",
                "reader.css",
                HOST_DEFINITIONS,
                "hosts/tauri.js",
                "vendor/dompurify.js",
                "vendor/highlight.swift.bundle.js",
                "host-bridge.js",
                "diagram-viewport.js",
                "renderer.js",
            ]
        );
        for path in tauri {
            assert_eq!(renderer_file(path).status(), StatusCode::OK, "{path}");
        }
    }

    /// The document does not load Mermaid: the renderer loads it on first use, for a document with
    /// a diagram (SPEC-008 T2.5), so the protocol must still serve the path the renderer names.
    #[test]
    fn the_renderer_loads_mermaid_on_demand_from_a_served_path() {
        const MERMAID: &str = "vendor/mermaid.js";
        assert!(!include_str!("../../../../renderer/hosts/tauri.html").contains(MERMAID));
        assert!(
            include_str!("../../../../renderer/renderer.js")
                .contains(&format!("const mermaidScriptPath = \"{MERMAID}\";"))
        );
        assert_eq!(renderer_file(MERMAID).status(), StatusCode::OK);
    }

    #[test]
    fn an_attachment_is_served_with_its_media_type_unsniffed_and_cached_for_good() {
        let image = attachment_response(Ok(("image/png".into(), vec![1, 2, 3])));
        assert_eq!(image.status(), StatusCode::OK);
        let headers = image.headers();
        assert_eq!(headers[header::CONTENT_TYPE], "image/png");
        assert_eq!(headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
        assert_eq!(
            headers[header::CACHE_CONTROL],
            "private, max-age=31536000, immutable"
        );
        assert!(!headers.contains_key(header::CONTENT_DISPOSITION));
        assert_eq!(image.body().as_ref(), [1, 2, 3]);

        let file = attachment_response(Ok(("application/pdf".into(), vec![4])));
        assert_eq!(file.headers()[header::CONTENT_DISPOSITION], "attachment");
    }

    #[test]
    fn an_unreferenced_attachment_is_not_found_and_a_failure_is_not_cached() {
        for missing in [
            WorkbenchError::NotFound("none".into()),
            WorkbenchError::InvalidInput("not a digest".into()),
        ] {
            let refused = attachment_response(Err(missing));
            assert_eq!(refused.status(), StatusCode::NOT_FOUND);
            assert_eq!(refused.headers()[header::CACHE_CONTROL], "no-store");
        }
        let failed = attachment_response(Err(WorkbenchError::Io("disk".into())));
        assert_eq!(failed.status(), StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(failed.headers()[header::CACHE_CONTROL], "no-store");
        let unreachable = attachment_response(Err(WorkbenchError::Unavailable("offline".into())));
        assert_eq!(unreachable.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(unreachable.headers()[header::CACHE_CONTROL], "no-store");
    }

    #[test]
    fn the_renderer_serves_nothing_else() {
        for path in [
            "/",
            "/protocol.json",
            "/hosts/webkit.js",
            "/../Cargo.toml",
            "/index.html/",
        ] {
            assert_eq!(
                renderer_file(path).status(),
                StatusCode::NOT_FOUND,
                "{path}"
            );
        }
    }

    #[test]
    fn the_content_policy_names_explicit_origins_and_allows_no_inline_script() {
        let policy = content_security_policy();
        let directive = |name: &str| {
            policy
                .split("; ")
                .find_map(|part| part.strip_prefix(&format!("{name} ")))
                .unwrap_or_else(|| panic!("{policy} has no {name}"))
                .to_owned()
        };
        assert_eq!(directive("default-src"), "'none'");
        assert_eq!(directive("script-src"), origins::RENDERER);
        assert_eq!(
            directive("style-src"),
            format!("{} 'unsafe-inline'", origins::RENDERER)
        );
        assert_eq!(directive("font-src"), origins::RENDERER);
        assert_eq!(directive("img-src"), origins::ASSET);
        assert_eq!(directive("connect-src"), "'none'");
        assert!(!policy.contains("'self'") && !policy.contains("unsafe-eval"));
    }

    /// The main window shows attachments from the asset origin and pending thumbnails from `blob:`
    /// URLs of files it holds, and no other image source (the development server aside).
    #[test]
    fn the_window_policy_allows_images_only_from_itself_blob_urls_and_the_asset_origin() {
        let config: serde_json::Value =
            serde_json::from_str(include_str!("../../tauri.conf.json")).expect("valid JSON");
        for (name, development) in [("csp", ""), ("devCsp", " http://127.0.0.1:5173")] {
            assert_eq!(
                config["app"]["security"][name]["img-src"],
                format!(
                    "'self' blob: http://peerspec-asset.localhost peerspec-asset://localhost{development}"
                ),
                "{name}"
            );
        }
    }

    /// The main window's policies keep every other source at `'self'` and allow frames only from
    /// the renderer, design and extension origins and, once completed at startup, the isolation
    /// frame.
    #[test]
    fn the_window_policy_allows_frames_only_from_the_content_origins_and_the_isolation_frame() {
        use tauri::utils::config::Csp;

        let config: serde_json::Value =
            serde_json::from_str(include_str!("../../tauri.conf.json")).expect("valid JSON");
        let isolation = origins::of_scheme("isolation-generated");
        for name in ["csp", "devCsp"] {
            let policy = &config["app"]["security"][name];
            assert_eq!(policy["default-src"], "'self'", "{name}");
            assert_eq!(
                policy["frame-src"],
                "http://peerspec-renderer.localhost peerspec-renderer://localhost \
                 http://peerspec-design.localhost peerspec-design://localhost \
                 http://peerspec-plugin.localhost peerspec-plugin://localhost",
                "{name}"
            );
            assert_eq!(policy["object-src"], "'none'", "{name}");
            let mut csp: Csp = serde_json::from_value(policy.clone()).expect("a CSP");
            add_frame_source(Some(&mut csp), &isolation);
            let Csp::DirectiveMap(mut directives) = csp else {
                panic!("{name} is a directive map");
            };
            let frames: Vec<String> = directives.remove("frame-src").expect("frame-src").into();
            assert_eq!(
                frames,
                [
                    "http://peerspec-renderer.localhost",
                    "peerspec-renderer://localhost",
                    "http://peerspec-design.localhost",
                    "peerspec-design://localhost",
                    "http://peerspec-plugin.localhost",
                    "peerspec-plugin://localhost",
                    isolation.as_str()
                ],
                "{name}"
            );
        }
    }
}
