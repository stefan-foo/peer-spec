//! Pages as PDF and on paper (SPEC-034 D9): a design or a Markdown document is loaded as the page
//! of a window of its own (`app_windows::open_page_window`), without the application around it,
//! then saved with `Page.printToPDF` or handed to the engine's print dialog.
//!
//! - **Pages.** A design is a copy of the shown view (`Workbench::copy_design_view`), served by
//!   the design protocol with the frame's sandbox and policy. A document is the renderer's page
//!   (`renderer/hosts/tauri.html`) given the core's markup without discussion markers, in the
//!   light appearance, as paper is.
//! - **PDF.** The window is off-screen and never focused, like the capture window of the agent's look tool. The
//!   PDF is A4 with the page's backgrounds, and a page's own `@page` size wins
//!   ([`pdf_parameters`]). The window is closed after the export, whatever its outcome.
//! - **Print.** The window is an ordinary one titled after the file: the engine's print dialog is
//!   modal to the page it prints, so only the page is printed. The window closes itself once the
//!   page reports `afterprint` (the dialog closed), or when the person closes it.
//! - **Bounds.** Loading waits at most [`READY_TIMEOUT`], a PDF at most [`PDF_TIMEOUT`], and a PDF
//!   larger than [`MAXIMUM_PDF_BYTES`] is refused. Calls block on the engine's replies, which the
//!   main thread delivers: run them on a blocking thread.
//!
//! macOS (the system WebKit) has no such path yet: [`unavailable`] says so, and the interface
//! disables the entries.
// macOS builds the types for the commands but has no engine path that uses them.
#![cfg_attr(not(any(target_os = "windows", target_os = "linux")), allow(dead_code))]

use std::fmt;
#[cfg(any(target_os = "windows", target_os = "linux"))]
use std::time::{Duration, Instant};

use super::{CaptureFailure, decode_base64};

/// A4 in inches, the unit `Page.printToPDF` takes.
const A4_INCHES: (f64, f64) = (8.27, 11.69);
/// The largest PDF an export writes.
const MAXIMUM_PDF_BYTES: usize = 64 * 1024 * 1024;
/// How long a page may take to load with its fonts, images and diagrams.
#[cfg(any(target_os = "windows", target_os = "linux"))]
const READY_TIMEOUT: Duration = Duration::from_secs(20);
/// How long the engine may take to lay out and write the PDF. The probe measured about half a
/// second for 14 pages and a second for 1.3 MB of PDF (evidence `pdf-print-probe.md`).
#[cfg(any(target_os = "windows", target_os = "linux"))]
const PDF_TIMEOUT: Duration = Duration::from_secs(60);
/// How long a print window waits for its dialog to close before it is left to the person.
#[cfg(any(target_os = "windows", target_os = "linux"))]
const PRINT_DIALOG_WAIT: Duration = Duration::from_secs(60 * 60);
/// How often a print window asks whether its dialog closed.
#[cfg(any(target_os = "windows", target_os = "linux"))]
const PRINT_POLL: Duration = Duration::from_millis(500);

/// What a page window shows.
pub(crate) enum ExportedPage {
    /// A design: the URL of a copy of the shown view, registered for the page window.
    Design { url: String },
    /// A Markdown document: the core's markup, which the renderer's page renders, and the file
    /// name it is titled with (a print dialog's header shows the title).
    Document { markup: String, name: String },
}

impl ExportedPage {
    /// The address the page window loads.
    fn address(&self) -> String {
        match self {
            Self::Design { url } => url.clone(),
            Self::Document { .. } => format!(
                "{}/index.html",
                crate::content::origin_of(crate::content::RENDERER_SCHEME)
            ),
        }
    }
}

/// Why a page could not be saved as PDF or printed. Its text is shown to the person.
#[derive(Debug)]
pub(crate) enum PageFailure {
    /// This platform has no path yet (macOS).
    #[cfg_attr(any(target_os = "windows", target_os = "linux"), allow(dead_code))]
    Unsupported,
    /// The page window could not be opened.
    Window(String),
    /// The page did not load (with its fonts, images and diagrams) in time.
    NotReady,
    /// The engine did not answer, refused or answered something unreadable.
    Engine(CaptureFailure),
    /// The engine's answer was not a PDF.
    NotPdf,
    /// The PDF is larger than [`MAXIMUM_PDF_BYTES`].
    TooLarge,
}

impl From<CaptureFailure> for PageFailure {
    fn from(failure: CaptureFailure) -> Self {
        Self::Engine(failure)
    }
}

impl fmt::Display for PageFailure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unsupported => formatter.write_str(UNAVAILABLE),
            Self::Window(detail) => {
                write!(formatter, "The page could not be opened ({detail}).")
            }
            Self::NotReady => formatter.write_str("The page did not finish loading in time."),
            Self::Engine(CaptureFailure::TimedOut) => {
                formatter.write_str("The web engine did not answer in time.")
            }
            Self::Engine(CaptureFailure::Refused(detail)) => {
                write!(formatter, "The web engine refused it ({detail}).")
            }
            Self::Engine(failure) => write!(formatter, "The web engine failed ({failure})."),
            Self::NotPdf => formatter.write_str("The web engine's PDF could not be read."),
            Self::TooLarge => formatter.write_str("The PDF is larger than 64 MiB."),
        }
    }
}

/// The reason the entries are unavailable on a platform without a path.
const UNAVAILABLE: &str = "Not available on macOS yet";

/// Why pages cannot be saved as PDF or printed on this platform, or `None` where they can.
pub(crate) fn unavailable() -> Option<&'static str> {
    if cfg!(any(target_os = "windows", target_os = "linux")) {
        None
    } else {
        Some(UNAVAILABLE)
    }
}

/// The `Page.printToPDF` parameters of an export: A4, the page's backgrounds, the page's own
/// `@page` size where it declares one, the engine's default margins, and the PDF in the reply.
pub(crate) fn pdf_parameters() -> serde_json::Value {
    serde_json::json!({
        "paperWidth": A4_INCHES.0,
        "paperHeight": A4_INCHES.1,
        "printBackground": true,
        "preferCSSPageSize": true,
        "transferMode": "ReturnAsBase64",
    })
}

/// The PDF of a `Page.printToPDF` result. Errors: [`PageFailure::NotPdf`] for a result without
/// base64 `data` or whose bytes are not a PDF, [`PageFailure::TooLarge`].
pub(crate) fn pdf_bytes(result: &serde_json::Value) -> Result<Vec<u8>, PageFailure> {
    let data = result
        .get("data")
        .and_then(serde_json::Value::as_str)
        .ok_or(PageFailure::NotPdf)?;
    // Base64 holds three bytes in four characters; refuse before decoding what cannot fit.
    if data.len() / 4 * 3 > MAXIMUM_PDF_BYTES + 2 {
        return Err(PageFailure::TooLarge);
    }
    let bytes = decode_base64(data).ok_or(PageFailure::NotPdf)?;
    if bytes.len() > MAXIMUM_PDF_BYTES {
        return Err(PageFailure::TooLarge);
    }
    if !bytes.starts_with(b"%PDF-") {
        return Err(PageFailure::NotPdf);
    }
    Ok(bytes)
}

impl super::DesignCapture {
    /// Saves `page` as PDF in the off-screen page window `label` and closes the window. Blocks
    /// while the engine answers; call it off the main thread.
    #[cfg(any(target_os = "windows", target_os = "linux"))]
    pub(crate) fn page_pdf(
        &self,
        app: &tauri::AppHandle,
        label: &str,
        page: &ExportedPage,
    ) -> Result<Vec<u8>, PageFailure> {
        let window = PageWindow::open(
            self,
            app,
            label,
            page,
            crate::app_windows::PageWindowShown::OffScreen,
        )?;
        let pdf = window
            .show(page)
            .and_then(|()| {
                window
                    .engine
                    .call("Page.printToPDF", pdf_parameters(), PDF_TIMEOUT)
                    .map_err(PageFailure::from)
            })
            .and_then(|result| pdf_bytes(&result));
        window.close();
        pdf
    }

    /// Shows `page` in a page window titled `title` and opens the engine's print dialog over it;
    /// the window closes itself once the dialog closed (on its own thread). Blocks until the
    /// dialog is asked for; call it off the main thread.
    #[cfg(any(target_os = "windows", target_os = "linux"))]
    pub(crate) fn print_page(
        &self,
        app: &tauri::AppHandle,
        label: &str,
        title: String,
        page: &ExportedPage,
    ) -> Result<(), PageFailure> {
        let window = PageWindow::open(
            self,
            app,
            label,
            page,
            crate::app_windows::PageWindowShown::Print { title },
        )?;
        let asked = window.show(page).and_then(|()| window.print());
        match asked {
            Ok(()) => {
                let app = app.clone();
                std::thread::spawn(move || window.close_after_printing(&app));
                Ok(())
            }
            Err(failure) => {
                window.close();
                Err(failure)
            }
        }
    }

    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    pub(crate) fn page_pdf(
        &self,
        _app: &tauri::AppHandle,
        _label: &str,
        _page: &ExportedPage,
    ) -> Result<Vec<u8>, PageFailure> {
        Err(PageFailure::Unsupported)
    }

    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    pub(crate) fn print_page(
        &self,
        _app: &tauri::AppHandle,
        _label: &str,
        _title: String,
        _page: &ExportedPage,
    ) -> Result<(), PageFailure> {
        Err(PageFailure::Unsupported)
    }
}

/// An open page window and how to drive its page; closed by [`Self::close`].
#[cfg(any(target_os = "windows", target_os = "linux"))]
struct PageWindow {
    window: tauri::WebviewWindow,
    engine: super::cef::Engine,
}

#[cfg(any(target_os = "windows", target_os = "linux"))]
impl PageWindow {
    fn open(
        capture: &super::DesignCapture,
        app: &tauri::AppHandle,
        label: &str,
        page: &ExportedPage,
        shown: crate::app_windows::PageWindowShown,
    ) -> Result<Self, PageFailure> {
        let address = tauri::Url::parse(&page.address())
            .map_err(|error| PageFailure::Window(error.to_string()))?;
        let window = crate::app_windows::open_page_window(app, label, address, shown)
            .map_err(|error| PageFailure::Window(error.to_string()))?;
        match super::cef::Engine::observe(window.as_ref(), &capture.replies, &capture.observed) {
            Ok(engine) => Ok(Self { window, engine }),
            Err(failure) => {
                let _ = window.destroy();
                Err(failure.into())
            }
        }
    }

    /// Waits until the page loaded with its fonts and images (a document is rendered first) and
    /// painted twice. A new window has no page to evaluate in until its first document commits,
    /// so a refusal is asked again until the deadline.
    fn show(&self, page: &ExportedPage) -> Result<(), PageFailure> {
        let deadline = Instant::now() + READY_TIMEOUT;
        let address = serde_json::Value::String(page.address());
        let loaded = match page {
            ExportedPage::Design { .. } => format!(
                "location.href.split('#')[0] === {address} && document.readyState === 'complete'"
            ),
            ExportedPage::Document { .. } => format!(
                "location.href === {address} && document.readyState === 'complete' \
                 && typeof window.peerSpecRender === 'function'"
            ),
        };
        loop {
            match self.engine.evaluate(&loaded, false, super::CAPTURE_TIMEOUT) {
                Ok(serde_json::Value::Bool(true)) => break,
                Ok(_) | Err(CaptureFailure::Refused(_)) => {}
                Err(failure) => return Err(failure.into()),
            }
            if Instant::now() >= deadline {
                return Err(PageFailure::NotReady);
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let render = match page {
            ExportedPage::Design { .. } => String::new(),
            ExportedPage::Document { markup, name } => {
                // Paper is light, whatever the application's appearance.
                self.engine.call(
                    "Emulation.setEmulatedMedia",
                    serde_json::json!({
                        "features": [{"name": "prefers-color-scheme", "value": "light"}],
                    }),
                    super::CAPTURE_TIMEOUT,
                )?;
                format!(
                    "await window.peerSpecRender({}, 'export', {{}}, false, null); document.title = {};",
                    serde_json::Value::String(markup.clone()),
                    serde_json::Value::String(name.clone())
                )
            }
        };
        // A lazy image beyond the small window never starts loading, so it would never complete:
        // every image is made eager first, as the PDF shows the whole page.
        let settled = format!(
            "(async () => {{ {render}
              for (const image of document.images) image.loading = 'eager';
              await Promise.all(Array.from(document.images, (image) => image.complete ? null :
                new Promise((done) => {{
                  image.addEventListener('load', done, {{ once: true }});
                  image.addEventListener('error', done, {{ once: true }});
                }})));
              await document.fonts.ready;
              await new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done)));
              return true; }})()"
        );
        let wait = deadline.saturating_duration_since(Instant::now());
        match self
            .engine
            .evaluate(&settled, true, wait.max(Duration::from_secs(1)))
        {
            Ok(serde_json::Value::Bool(true)) => Ok(()),
            Err(CaptureFailure::TimedOut) => Err(PageFailure::NotReady),
            Ok(_) => Err(PageFailure::NotReady),
            Err(failure) => Err(failure.into()),
        }
    }

    /// Opens the engine's print dialog over the page, after noting when it closes.
    fn print(&self) -> Result<(), PageFailure> {
        self.engine.evaluate(
            "window.addEventListener('afterprint', () => { window.peerSpecPrinted = true; }, \
             { once: true }); true",
            false,
            super::CAPTURE_TIMEOUT,
        )?;
        self.window
            .print()
            .map_err(|error| PageFailure::Engine(CaptureFailure::Refused(error.to_string())))
    }

    /// Closes the window once its print dialog closed. A window the person closed first is gone;
    /// one whose dialog stays open longer than [`PRINT_DIALOG_WAIT`] is left to the person.
    fn close_after_printing(self, app: &tauri::AppHandle) {
        use tauri::Manager as _;
        let deadline = Instant::now() + PRINT_DIALOG_WAIT;
        while Instant::now() < deadline {
            std::thread::sleep(PRINT_POLL);
            if app.get_webview_window(self.window.label()).is_none() {
                return;
            }
            if let Ok(serde_json::Value::Bool(true)) = self.engine.evaluate(
                "window.peerSpecPrinted === true",
                false,
                super::CAPTURE_TIMEOUT,
            ) {
                self.close();
                return;
            }
        }
    }

    /// Closes the window; its design views end and its observer is forgotten when it is
    /// destroyed (`lib.rs`).
    fn close(self) {
        if let Err(error) = self.window.destroy() {
            crate::log::warning(
                "desktop.page_export",
                format_args!("could not close a page window: {error}"),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pdf_export_asks_for_a4_with_backgrounds_and_the_pages_own_size() {
        let parameters = pdf_parameters();
        assert_eq!(parameters["paperWidth"], 8.27);
        assert_eq!(parameters["paperHeight"], 11.69);
        assert_eq!(parameters["printBackground"], true);
        assert_eq!(parameters["preferCSSPageSize"], true);
        assert_eq!(parameters["transferMode"], "ReturnAsBase64");
    }

    #[test]
    fn only_a_base64_pdf_within_the_limit_is_accepted() {
        // "%PDF-1.7\n" in base64.
        let pdf = serde_json::json!({ "data": "JVBERi0xLjcK" });
        assert_eq!(pdf_bytes(&pdf).unwrap(), b"%PDF-1.7\n");
        // A PNG signature is not a PDF.
        let png = serde_json::json!({ "data": "iVBORw0KGgo=" });
        assert!(matches!(pdf_bytes(&png), Err(PageFailure::NotPdf)));
        for unreadable in [
            serde_json::json!({}),
            serde_json::json!({ "data": 1 }),
            serde_json::json!({ "data": "not base64!" }),
        ] {
            assert!(matches!(pdf_bytes(&unreadable), Err(PageFailure::NotPdf)));
        }
        let huge = "A".repeat((MAXIMUM_PDF_BYTES / 3 + 2) * 4);
        assert!(matches!(
            pdf_bytes(&serde_json::json!({ "data": huge })),
            Err(PageFailure::TooLarge)
        ));
    }

    #[test]
    fn a_document_page_is_the_renderers_page() {
        let page = ExportedPage::Document {
            markup: "<p>x</p>".into(),
            name: "requirements.md".into(),
        };
        assert_eq!(
            page.address(),
            format!(
                "{}/index.html",
                crate::content::origin_of("peerspec-renderer")
            )
        );
        let design = ExportedPage::Design {
            url: "http://peerspec-design.localhost/abc/x.html".into(),
        };
        assert_eq!(
            design.address(),
            "http://peerspec-design.localhost/abc/x.html"
        );
    }
}
