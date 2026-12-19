//! Pages as PDF and on paper (SPEC-034 D9): the design view's Export menu and the document "…"
//! menu save the shown design or document as an A4 PDF through the native Save dialog, or print
//! it, without the application around it. The host renders each in a window of its own
//! (`design_capture::page_export`); the PDF's bytes stay in process and never cross the
//! interface's channel. A design is named by the calling window's view, which must be its own.
//!
//! macOS has no rendering path yet: [`page_export_unavailable`] says so and the interface disables
//! the entries; the commands refuse there.

use peer_spec_core::{Lane, Workbench, WorkbenchError, WorkbenchFailure};
use tauri::{AppHandle, State};

use super::{failure, submit, workbench};
use crate::content::DESIGN_SCHEME;
use crate::design_capture::{DesignCapture, ExportedPage, PageFailure};
use crate::state::LaunchedWorkbench;

/// Debug builds only: when set to a path, a PDF export writes there instead of asking with the
/// Save dialog, so a real-window scenario can check the file (SPEC-034 D9).
#[cfg(debug_assertions)]
const EXPORT_PATH_VARIABLE: &str = "PEER_SPEC_DEBUG_EXPORT_PATH";

/// Why pages cannot be saved as PDF or printed on this platform, or `null` where they can: the
/// interface disables Export as PDF and Print with this as their tooltip.
#[tauri::command(rename_all = "snake_case")]
pub async fn page_export_unavailable() -> Result<Option<String>, WorkbenchFailure> {
    Ok(crate::design_capture::page_export_unavailable().map(str::to_owned))
}

/// Saves the calling window's design view `view_id` as an A4 PDF of the whole page, with its own
/// print styles and backgrounds, through the native Save dialog. Cancellation writes nothing.
/// Errors: `not_found` for a view the window does not have, `unavailable` when the page cannot be
/// rendered or the file written.
#[tauri::command(rename_all = "snake_case")]
pub async fn export_design_pdf(
    app: AppHandle,
    launched: State<'_, LaunchedWorkbench>,
    capture: State<'_, DesignCapture>,
    window: tauri::WebviewWindow,
    view_id: String,
) -> Result<(), WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    let label = crate::app_windows::new_page_window_label();
    let (file_name, page) = design_page(&workbench, &window, &view_id, &label)?;
    let pdf = render_pdf(app, capture.inner().clone(), label.clone(), page).await;
    // The copy ends with its window; this ends it also when no window was opened.
    workbench.end_design_views_of_window(&label);
    save_pdf(&window, pdf?, &file_name, "Export design as PDF").await
}

/// Prints the calling window's design view `view_id` alone: a window shows the page with the
/// engine's print dialog over it and closes once the dialog closes. Returns when the dialog is
/// shown. Errors as [`export_design_pdf`].
#[tauri::command(rename_all = "snake_case")]
pub async fn print_design(
    app: AppHandle,
    launched: State<'_, LaunchedWorkbench>,
    capture: State<'_, DesignCapture>,
    window: tauri::WebviewWindow,
    view_id: String,
) -> Result<(), WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    let label = crate::app_windows::new_page_window_label();
    let (file_name, page) = design_page(&workbench, &window, &view_id, &label)?;
    let printed = print(
        app,
        capture.inner().clone(),
        label.clone(),
        &file_name,
        page,
    )
    .await;
    if printed.is_err() {
        workbench.end_design_views_of_window(&label);
    }
    printed
}

/// Saves the saved document `relative_path` as the reader renders it, without discussion marks,
/// as an A4 PDF through the native Save dialog. Cancellation writes nothing. Errors: those of
/// `read_document`, and `unavailable` when the page cannot be rendered or the file written.
#[tauri::command(rename_all = "snake_case")]
pub async fn export_document_pdf(
    app: AppHandle,
    launched: State<'_, LaunchedWorkbench>,
    capture: State<'_, DesignCapture>,
    window: tauri::WebviewWindow,
    specification_id: String,
    relative_path: String,
) -> Result<(), WorkbenchFailure> {
    let (name, page) = document_page(&launched, specification_id, relative_path).await?;
    let label = crate::app_windows::new_page_window_label();
    let pdf = render_pdf(app, capture.inner().clone(), label, page).await?;
    save_pdf(&window, pdf, &name, "Export document as PDF").await
}

/// Prints the saved document `relative_path` as the reader renders it, alone, as
/// [`print_design`] prints a design. Errors as [`export_document_pdf`].
#[tauri::command(rename_all = "snake_case")]
pub async fn print_document(
    app: AppHandle,
    launched: State<'_, LaunchedWorkbench>,
    capture: State<'_, DesignCapture>,
    specification_id: String,
    relative_path: String,
) -> Result<(), WorkbenchFailure> {
    let (name, page) = document_page(&launched, specification_id, relative_path).await?;
    let label = crate::app_windows::new_page_window_label();
    print(app, capture.inner().clone(), label, &name, page).await
}

/// The file name of the calling window's design view `view_id` and its page: a copy of the view
/// registered for the page window `label`, which ends with that window.
fn design_page(
    workbench: &Workbench,
    window: &tauri::WebviewWindow,
    view_id: &str,
    label: &str,
) -> Result<(String, ExportedPage), WorkbenchFailure> {
    let copy = workbench
        .copy_design_view(
            window.label(),
            view_id,
            label,
            &crate::content::origin_of(DESIGN_SCHEME),
        )
        .map_err(failure)?;
    Ok((copy.file_name, ExportedPage::Design { url: copy.url }))
}

/// The file name of the document `relative_path` and its page: the core's markup of the saved
/// document.
async fn document_page(
    launched: &LaunchedWorkbench,
    specification_id: String,
    relative_path: String,
) -> Result<(String, ExportedPage), WorkbenchFailure> {
    let workbench = workbench(launched)?;
    let document = submit(Lane::Interactive, move |cancellation| {
        workbench.read_document_with_cancellation(&specification_id, &relative_path, &cancellation)
    })
    .await?;
    let name = document
        .relative_path
        .rsplit('/')
        .next()
        .unwrap_or_default()
        .to_owned();
    let page = ExportedPage::Document {
        markup: document.html,
        name: name.clone(),
    };
    Ok((name, page))
}

/// Renders `page` as PDF in the page window `label` on a blocking thread: the engine answers on
/// the main thread.
async fn render_pdf(
    app: AppHandle,
    capture: DesignCapture,
    label: String,
    page: ExportedPage,
) -> Result<Vec<u8>, WorkbenchFailure> {
    tauri::async_runtime::spawn_blocking(move || capture.page_pdf(&app, &label, &page))
        .await
        .map_err(|error| unavailable(format!("The PDF could not be made: {error}")))?
        .map_err(page_failure)
}

/// Shows `page` in the page window `label` with the print dialog over it, titled after `name`.
async fn print(
    app: AppHandle,
    capture: DesignCapture,
    label: String,
    name: &str,
    page: ExportedPage,
) -> Result<(), WorkbenchFailure> {
    let title = format!("Print {name}");
    tauri::async_runtime::spawn_blocking(move || capture.print_page(&app, &label, title, &page))
        .await
        .map_err(|error| unavailable(format!("The page could not be printed: {error}")))?
        .map_err(page_failure)
}

/// Lets the person save `pdf` as `<name without extension>.pdf` with the native Save dialog
/// titled `title`; cancellation writes nothing.
async fn save_pdf(
    window: &tauri::WebviewWindow,
    pdf: Vec<u8>,
    name: &str,
    title: &str,
) -> Result<(), WorkbenchFailure> {
    let stem = std::path::Path::new(name)
        .file_stem()
        .and_then(|stem| stem.to_str())
        .filter(|stem| !stem.is_empty())
        .ok_or_else(|| {
            failure(WorkbenchError::InvalidInput(
                "The page has no file name.".into(),
            ))
        })?;
    let written =
        |error: std::io::Error| unavailable(format!("The PDF could not be saved: {error}"));
    #[cfg(debug_assertions)]
    if let Some(path) = std::env::var_os(EXPORT_PATH_VARIABLE).filter(|path| !path.is_empty()) {
        return std::fs::write(path, &pdf).map_err(written);
    }
    let chosen = rfd::AsyncFileDialog::new()
        .set_parent(window)
        .set_title(title)
        .set_file_name(format!("{stem}.pdf"))
        .add_filter("PDF document", &["pdf"])
        .save_file()
        .await;
    if let Some(file) = chosen {
        file.write(&pdf).await.map_err(written)?;
    }
    Ok(())
}

fn page_failure(page: PageFailure) -> WorkbenchFailure {
    unavailable(page.to_string())
}

fn unavailable(message: String) -> WorkbenchFailure {
    failure(WorkbenchError::Unavailable(message))
}
