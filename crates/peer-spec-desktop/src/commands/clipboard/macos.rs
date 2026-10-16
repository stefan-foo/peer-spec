//! macOS plain-text pasteboard writes through system frameworks, without a WebKit user gesture.
//! Call only on the application thread: the Pasteboard APIs are not thread safe. No clipboard reads
//! are exposed to the interface, and the text is always UTF-8 plain text, never interpreted as RTF.

use std::ffi::{CStr, c_char, c_void};
use std::ptr::{self, NonNull};

use peer_spec_core::WorkbenchError;

type CfRef = *const c_void;
type PasteboardRef = *mut c_void;

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFStringCreateWithCString(allocator: CfRef, text: *const c_char, encoding: u32) -> CfRef;
    fn CFDataCreate(allocator: CfRef, bytes: *const u8, length: isize) -> CfRef;
    fn CFRelease(value: CfRef);
}

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn PasteboardCreate(name: CfRef, pasteboard: *mut PasteboardRef) -> i32;
    fn PasteboardClear(pasteboard: PasteboardRef) -> i32;
    fn PasteboardPutItemFlavor(
        pasteboard: PasteboardRef,
        item: *mut c_void,
        flavor: CfRef,
        data: CfRef,
        flags: u32,
    ) -> i32;
}

/// One non-null Create-rule Core Foundation reference, released on the thread that created it.
struct OwnedCf(NonNull<c_void>);

impl OwnedCf {
    /// Takes ownership of a Create-rule result, refusing allocation failure before any pasteboard change.
    fn new(value: CfRef) -> Result<Self, WorkbenchError> {
        NonNull::new(value.cast_mut()).map(Self).ok_or_else(|| {
            WorkbenchError::Unavailable("The clipboard could not allocate its text.".into())
        })
    }

    fn as_ptr(&self) -> CfRef {
        self.0.as_ptr()
    }
}

impl Drop for OwnedCf {
    fn drop(&mut self) {
        // SAFETY: new accepts only owned, non-null Create-rule results; this owner releases once.
        unsafe { CFRelease(self.as_ptr()) };
    }
}

fn string(value: &CStr) -> Result<OwnedCf, WorkbenchError> {
    // SAFETY: value is NUL-terminated and lives through the call, which copies it as UTF-8.
    OwnedCf::new(unsafe { CFStringCreateWithCString(ptr::null(), value.as_ptr(), 0x0800_0100) })
}

fn checked(status: i32) -> Result<(), WorkbenchError> {
    if status == 0 {
        Ok(())
    } else {
        Err(WorkbenchError::Unavailable(format!(
            "The macOS clipboard could not accept the text (error {status})."
        )))
    }
}

/// Copies exact Unicode text into the general pasteboard. Runs only on the application thread.
/// Success means macOS accepted the plain-text flavor; no browser permission or clipboard read is used.
pub(super) fn write(text: &str) -> Result<(), WorkbenchError> {
    let name = string(c"com.apple.pasteboard.clipboard")?;
    let mut pasteboard = ptr::null_mut();
    // SAFETY: name is a live CFString; pasteboard is a writable out parameter. Success owns one CFType.
    checked(unsafe { PasteboardCreate(name.as_ptr(), &mut pasteboard) })?;
    let pasteboard = OwnedCf::new(pasteboard)?;
    write_to(&pasteboard, text)
}

fn write_to(pasteboard: &OwnedCf, text: &str) -> Result<(), WorkbenchError> {
    let flavor = string(c"public.utf8-plain-text")?;
    // SAFETY: text supplies text.len() valid UTF-8 bytes, copied by CFDataCreate. Rust slices fit isize.
    let data =
        OwnedCf::new(unsafe { CFDataCreate(ptr::null(), text.as_ptr(), text.len() as isize) })?;
    // SAFETY: pasteboard is a live owned PasteboardRef. Clear takes ownership before the write.
    checked(unsafe { PasteboardClear(pasteboard.0.as_ptr()) })?;
    // SAFETY: the board, flavor and data remain live through the call. Item 1 is an opaque identifier,
    // never dereferenced by the API; flags 0 publishes immediate, ordinary plain text.
    checked(unsafe {
        PasteboardPutItemFlavor(
            pasteboard.0.as_ptr(),
            ptr::without_provenance_mut(1),
            flavor.as_ptr(),
            data.as_ptr(),
            0,
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    unsafe extern "C" {
        fn PasteboardCopyItemFlavorData(
            board: PasteboardRef,
            item: *mut c_void,
            flavor: CfRef,
            data: *mut CfRef,
        ) -> i32;
        fn CFDataGetLength(data: CfRef) -> isize;
        fn CFDataGetBytePtr(data: CfRef) -> *const u8;
    }

    #[test]
    fn native_copy_preserves_unicode_and_code_as_plain_text() {
        let mut board = ptr::null_mut();
        // SAFETY: a null name creates a private unique pasteboard, leaving the system clipboard intact.
        checked(unsafe { PasteboardCreate(ptr::null(), &mut board) }).unwrap();
        let board = OwnedCf::new(board).unwrap();
        let flavor = string(c"public.utf8-plain-text").unwrap();
        for text in [
            "let answer = 42;\n\t// Živeli 🦀\n",
            "{\\rtf1 this is code, not rich text}",
        ] {
            write_to(&board, text).unwrap();
            let mut data = ptr::null();
            // SAFETY: the board and flavor are live; a successful copy returns an owned CFData.
            checked(unsafe {
                PasteboardCopyItemFlavorData(
                    board.0.as_ptr(),
                    ptr::without_provenance_mut(1),
                    flavor.as_ptr(),
                    &mut data,
                )
            })
            .unwrap();
            let data = OwnedCf::new(data).unwrap();
            // SAFETY: data is live CFData; its returned buffer remains valid for its reported length.
            let bytes = unsafe {
                std::slice::from_raw_parts(
                    CFDataGetBytePtr(data.as_ptr()),
                    CFDataGetLength(data.as_ptr()) as usize,
                )
            };
            assert_eq!(bytes, text.as_bytes());
        }
    }
}
