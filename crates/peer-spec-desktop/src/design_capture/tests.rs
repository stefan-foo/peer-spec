//! The size policy, the request message and the DevTools reply matching of design capture
//! (SPEC-024 T4.3). The engine is a closure here; the real-window check is the e2e scenario
//! `design-screenshot`.

use super::*;

/// A PNG of `width` x `height` (a valid header; the core reads only that) padded to `bytes`.
fn png(width: u32, height: u32, bytes: usize) -> Vec<u8> {
    let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
    png.extend(width.to_be_bytes());
    png.extend(height.to_be_bytes());
    png.extend([8, 6, 0, 0, 0, 0, 0, 0, 0]);
    png.resize(png.len().max(bytes), 0);
    png
}

/// A baseline JPEG of `width` x `height` padded to `bytes`.
fn jpeg(width: u32, height: u32, bytes: usize) -> Vec<u8> {
    let mut jpeg = vec![0xff, 0xd8, 0xff, 0xc0, 0x00, 0x11, 0x08];
    jpeg.extend((height as u16).to_be_bytes());
    jpeg.extend((width as u16).to_be_bytes());
    jpeg.extend([3, 1, 0x22, 0, 2, 0x11, 1, 3, 0x11, 1, 0xff, 0xd9]);
    jpeg.resize(jpeg.len().max(bytes), 0);
    jpeg
}

fn clip(width: f64, height: f64, frame_scale: f64) -> DesignPictureClip {
    DesignPictureClip {
        screen_path: "designs/checkout.html".into(),
        x: 224.0,
        y: 96.0,
        width,
        height,
        frame_scale,
        place: None,
    }
}

const LIMIT: usize = peer_spec_core::attachments::MAX_IMAGE_BYTES as usize;

/// The T4.1 probe's frame: 952 x 688 CSS px unscaled at a device scale of 1.25 is captured at
/// scale 0.8 and yields the design's CSS size.
#[test]
fn the_scale_divides_by_the_frame_and_device_scale() {
    let plan = CapturePlan::new(&clip(952.0, 688.0, 1.0), 1.25).unwrap();
    assert_eq!(plan.scale, 0.8);
    assert_eq!(plan.expected, (952, 688));
    // A phone design drawn at half size in a window of device scale 2.
    let plan = CapturePlan::new(&clip(196.5, 426.0, 0.5), 2.0).unwrap();
    assert_eq!(plan.scale, 1.0);
    assert_eq!(plan.expected, (393, 852));
}

#[test]
fn a_design_larger_than_the_edge_limit_is_reduced_to_it() {
    // A 3840 x 2160 design shown at a quarter of its size.
    let plan = CapturePlan::new(&clip(960.0, 540.0, 0.25), 1.0).unwrap();
    assert_eq!(plan.expected, (MAXIMUM_PICTURE_EDGE, 1449));
    assert!((plan.scale - 4.0 * 2576.0 / 3840.0).abs() < 1e-9);
}

#[test]
fn an_empty_or_broken_clip_is_not_visible() {
    for (clip, device_scale) in [
        (clip(0.0, 100.0, 1.0), 1.0),
        (clip(100.0, 0.5, 1.0), 1.0),
        (clip(100.0, 100.0, 0.0), 1.0),
        (clip(f64::NAN, 100.0, 1.0), 1.0),
        (clip(100.0, 100.0, 1.0), 0.0),
    ] {
        assert_eq!(
            CapturePlan::new(&clip, device_scale),
            Err(CaptureFailure::NotVisible)
        );
    }
}

#[test]
fn a_png_of_the_planned_size_is_taken_once() {
    let plan = CapturePlan::new(&clip(952.0, 688.0, 1.0), 1.25).unwrap();
    let mut requests = Vec::new();
    let bytes = capture_screen(&plan, |request| {
        requests.push(*request);
        Ok(png(952, 688, 40_000))
    })
    .unwrap();
    assert_eq!(bytes.len(), 40_000);
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].format, ImageFormat::Png);
    assert_eq!(requests[0].scale, 0.8);
}

#[test]
fn png_exports_keep_png_above_the_attachment_limit() {
    let plan = CapturePlan::new(&clip(1200.0, 2400.0, 1.0), 1.0).unwrap();
    let mut formats = Vec::new();
    let bytes = export_png(&plan, |request| {
        formats.push(request.format);
        Ok(png(1200, 2400, LIMIT + 1))
    })
    .unwrap();
    assert_eq!(bytes.len(), LIMIT + 1);
    assert_eq!(formats, [ImageFormat::Png]);
}

#[test]
fn png_exports_refuse_images_over_the_export_limit() {
    let plan = CapturePlan::new(&clip(100.0, 100.0, 1.0), 1.0).unwrap();
    assert_eq!(
        export_png(&plan, |_| Ok(png(100, 100, 32 * 1024 * 1024 + 1))),
        Err(CaptureFailure::Refused(
            "the PNG is larger than 32 MiB".into()
        ))
    );
}

#[test]
fn a_png_request_does_not_accept_a_different_image_format() {
    let plan = CapturePlan::new(&clip(100.0, 100.0, 1.0), 1.0).unwrap();
    assert_eq!(
        capture_png_screen(&plan, &mut |_| Ok(jpeg(100, 100, 1000))),
        Err(CaptureFailure::Unreadable)
    );
}

/// The engine drew at another device scale than the window reported (page zoom): the second
/// capture corrects the scale by the measured ratio.
#[test]
fn a_wrong_size_is_captured_again_at_the_corrected_scale() {
    let plan = CapturePlan::new(&clip(952.0, 688.0, 1.0), 1.0).unwrap();
    let mut scales = Vec::new();
    let bytes = capture_screen(&plan, |request| {
        scales.push(request.scale);
        // At 1.25 device pixels per CSS pixel, scale 1 gives 1190 x 860.
        let factor = request.scale * 1.25;
        Ok(png(
            (952.0 * factor).round() as u32,
            (688.0 * factor).round() as u32,
            1000,
        ))
    })
    .unwrap();
    assert_eq!(scales, [1.0, 0.8]);
    assert_eq!(
        peer_spec_core::attachments::image_header(&bytes),
        Some(("image/png", 952, 688))
    );
}

#[test]
fn a_png_over_the_byte_limit_is_taken_again_as_jpeg() {
    let plan = CapturePlan::new(&clip(1200.0, 2400.0, 1.0), 1.0).unwrap();
    let mut formats = Vec::new();
    let bytes = capture_screen(&plan, |request| {
        formats.push(request.format);
        Ok(match request.format {
            ImageFormat::Png => png(1200, 2400, LIMIT + 1),
            ImageFormat::Jpeg => jpeg(1200, 2400, LIMIT - 1),
        })
    })
    .unwrap();
    assert_eq!(formats, [ImageFormat::Png, ImageFormat::Jpeg]);
    assert_eq!(
        peer_spec_core::attachments::image_header(&bytes).map(|header| header.0),
        Some("image/jpeg")
    );
}

#[test]
fn a_jpeg_still_over_the_byte_limit_is_too_large() {
    let plan = CapturePlan::new(&clip(1200.0, 2400.0, 1.0), 1.0).unwrap();
    let result = capture_screen(&plan, |request| {
        Ok(match request.format {
            ImageFormat::Png => png(1200, 2400, LIMIT + 1),
            ImageFormat::Jpeg => jpeg(1200, 2400, LIMIT + 1),
        })
    });
    assert_eq!(result, Err(CaptureFailure::TooLarge));
}

#[test]
fn a_picture_over_the_edge_limit_after_correction_is_refused() {
    let plan = CapturePlan::new(&clip(2000.0, 1000.0, 1.0), 1.0).unwrap();
    let result = capture_screen(&plan, |_| Ok(png(2700, 1350, 1000)));
    assert_eq!(
        result,
        Err(CaptureFailure::TooWide {
            width: 2700,
            height: 1350
        })
    );
}

#[test]
fn an_answer_that_is_not_an_image_or_an_engine_failure_is_passed_on() {
    let plan = CapturePlan::new(&clip(100.0, 100.0, 1.0), 1.0).unwrap();
    assert_eq!(
        capture_screen(&plan, |_| Ok(b"GIF89a".to_vec())),
        Err(CaptureFailure::Unreadable)
    );
    assert_eq!(
        capture_screen(&plan, |_| Err(CaptureFailure::TimedOut)),
        Err(CaptureFailure::TimedOut)
    );
}

#[test]
fn the_request_message_carries_the_id_clip_scale_and_format() {
    let request = ScreenshotRequest {
        clip: ClipRect {
            x: 10.0,
            y: 20.5,
            width: 300.0,
            height: 200.0,
        },
        scale: 0.8,
        format: ImageFormat::Jpeg,
    };
    let message: serde_json::Value = serde_json::from_str(&request.devtools_message(42)).unwrap();
    assert_eq!(
        message,
        serde_json::json!({
            "id": 42,
            "method": "Page.captureScreenshot",
            "params": {
                "format": "jpeg",
                "quality": 90,
                "fromSurface": true,
                "clip": {"x": 10.0, "y": 20.5, "width": 300.0, "height": 200.0, "scale": 0.8},
            },
        })
    );
    let png: serde_json::Value = serde_json::from_str(
        &ScreenshotRequest {
            format: ImageFormat::Png,
            ..request
        }
        .devtools_message(7),
    )
    .unwrap();
    assert_eq!(png["params"]["format"], "png");
    assert!(png["params"].get("quality").is_none());
}

/// Results reach only the request that registered their id, once; another caller's result and a
/// result after the request stopped waiting are dropped.
#[test]
fn replies_are_matched_to_their_request_by_id() {
    let pending = PendingReplies::default();
    let first = pending.expect(1);
    let second = pending.expect(2);
    let reply = |text: &str| DevToolsReply {
        success: true,
        result: text.as_bytes().to_vec(),
    };
    assert!(!pending.deliver(999, reply("someone else's")));
    assert!(pending.deliver(2, reply("two")));
    assert!(pending.deliver(1, reply("one")));
    assert!(!pending.deliver(1, reply("again")));
    assert_eq!(first.try_recv().unwrap(), reply("one"));
    assert_eq!(second.try_recv().unwrap(), reply("two"));
    assert!(first.try_recv().is_err());

    let forgotten = pending.expect(3);
    pending.forget(3);
    assert!(!pending.deliver(3, reply("late")));
    assert!(forgotten.try_recv().is_err());
    // A request whose waiter is gone does not keep its reply.
    drop(pending.expect(4));
    assert!(!pending.deliver(4, reply("unread")));
}

#[test]
fn a_screenshot_reply_is_decoded_or_its_failure_named() {
    let ok = DevToolsReply {
        success: true,
        result: br#"{"data":"iVBORw0KGgo="}"#.to_vec(),
    };
    assert_eq!(screenshot_bytes(&ok).unwrap(), b"\x89PNG\r\n\x1a\n");
    let refused = DevToolsReply {
        success: false,
        result: br#"{"code":-32000,"message":"Unable to capture screenshot"}"#.to_vec(),
    };
    assert_eq!(
        screenshot_bytes(&refused),
        Err(CaptureFailure::Refused(
            "Unable to capture screenshot".into()
        ))
    );
    let empty = DevToolsReply {
        success: true,
        result: b"{}".to_vec(),
    };
    assert_eq!(screenshot_bytes(&empty), Err(CaptureFailure::Unreadable));
}

#[test]
fn base64_is_decoded_strictly() {
    assert_eq!(decode_base64("").unwrap(), b"");
    assert_eq!(decode_base64("Zg==").unwrap(), b"f");
    assert_eq!(decode_base64("Zm8=").unwrap(), b"fo");
    assert_eq!(decode_base64("Zm9vYmFy").unwrap(), b"foobar");
    assert_eq!(decode_base64("+/+/").unwrap(), [0xfb, 0xff, 0xbf]);
    for broken in ["Zg=", "Zg==Zg==", "Z===", "Zm9v YmFy", "Zm-_"] {
        assert_eq!(decode_base64(broken), None, "{broken}");
    }
}

/// Every reason fits the core's limit and reads after "No picture of ‹screen›: ".
#[test]
fn reasons_are_short_sentences() {
    for failure in [
        CaptureFailure::NotVisible,
        CaptureFailure::TimedOut,
        CaptureFailure::Refused("x".repeat(1000)),
        CaptureFailure::Unreadable,
        CaptureFailure::TooLarge,
        CaptureFailure::TooWide {
            width: 3000,
            height: 100,
        },
        CaptureFailure::Unsupported,
        CaptureFailure::Simulated,
    ] {
        let reason = failure.to_string();
        assert!(reason.chars().count() <= MAXIMUM_REASON_CHARS, "{reason}");
        assert!(
            reason.starts_with(|first: char| first.is_lowercase()),
            "{reason}"
        );
    }
}
