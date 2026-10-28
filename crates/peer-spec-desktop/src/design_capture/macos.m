// Snapshots of the app's WKWebView only. Called on the main thread through Tauri; no desktop
// capture API or Screen Recording permission is used. The C callback borrows NSData's bytes
// until it returns. A request ID, never a Rust allocation, survives asynchronous completion.
#import <AppKit/AppKit.h>
#import <WebKit/WebKit.h>

typedef void (*PeerSpecSnapshotCompletion)(uint64_t, uint32_t, const uint8_t *, size_t);

void peer_spec_snapshot_webview(const void *pointer, uint64_t requestID,
                                double x, double y, double width, double height, double scale,
                                bool jpeg, double timeoutSeconds, PeerSpecSnapshotCompletion complete) {
    WKWebView *webview = (__bridge WKWebView *)pointer;
    NSRect rect = NSMakeRect(x, y, width, height);
    if (![NSThread isMainThread] || !webview || !isfinite(scale) || scale <= 0 ||
        !isfinite(x) || !isfinite(y) || !isfinite(width) || !isfinite(height) ||
        width < 1 || height < 1 || !NSContainsRect(webview.bounds, rect)) {
        complete(requestID, 2, NULL, 0);
        return;
    }

    // Both completions run on the main queue. WebKit may answer after our deadline; that
    // completion must neither encode another image nor call the Rust recipient a second time.
    __block BOOL finished = NO;
    void (^finish)(uint32_t, NSData *) = ^(uint32_t status, NSData *data) {
        if (finished) return;
        finished = YES;
        complete(requestID, status, data.bytes, data.length);
    };
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, (int64_t)(timeoutSeconds * NSEC_PER_SEC)),
                   dispatch_get_main_queue(), ^{ finish(3, nil); });

    WKSnapshotConfiguration *configuration = [WKSnapshotConfiguration new];
    configuration.rect = rect;
    // WebKit multiplies this width in points by the backing scale. The shared capture policy
    // already includes its inverse, plus the frame scale and image-edge reduction.
    configuration.snapshotWidth = @(width * scale);
    configuration.afterScreenUpdates = YES;
    [webview takeSnapshotWithConfiguration:configuration completionHandler:^(NSImage *image, NSError *error) {
        if (finished) return;
        if (error || !image) {
            finish(1, nil);
            return;
        }
        CGImageRef pixels = [image CGImageForProposedRect:NULL context:nil hints:nil];
        if (!pixels) {
            finish(4, nil);
            return;
        }
        NSBitmapImageRep *bitmap = [[NSBitmapImageRep alloc] initWithCGImage:pixels];
        NSData *data = [bitmap representationUsingType:jpeg ? NSBitmapImageFileTypeJPEG : NSBitmapImageFileTypePNG
                                            properties:jpeg ? @{NSImageCompressionFactor: @0.9} : @{}];
        finish(data ? 0 : 4, data);
    }];
}
