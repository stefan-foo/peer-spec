package app.peerspec.phone.fixture;

import android.Manifest;
import android.app.Activity;
import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.os.SystemClock;
import android.view.View;

import java.io.File;
import java.nio.file.Files;
import java.util.ArrayList;

/** Runs only on a disposable emulator with a simulated camera and camera access pre-granted. */
final class PhotoCaptureFixture {
    private final NearbyRunner runner;

    PhotoCaptureFixture(NearbyRunner runner) { this.runner = runner; }

    void run() throws Exception {
        Context context = runner.getTargetContext();
        if (context.checkSelfPermission(Manifest.permission.CAMERA) != PackageManager.PERMISSION_GRANTED) {
            throw new IllegalStateException("Grant camera access on the test emulator first.");
        }
        File output = File.createTempFile("capture-", ".jpg", context.getCacheDir());
        try {
            capture(context, output, true);
            if (output.length() != 0) throw new IllegalStateException("Cancel wrote a photo");
            capture(context, output, false);
            if (output.length() == 0 || output.length() > 8 * 1024 * 1024) {
                throw new IllegalStateException("Missing or oversized photo");
            }
            BitmapFactory.Options bounds = new BitmapFactory.Options();
            bounds.inJustDecodeBounds = true;
            BitmapFactory.decodeFile(output.getPath(), bounds);
            if (!"image/jpeg".equals(bounds.outMimeType) || bounds.outWidth <= 0 || bounds.outHeight <= 0
                    || bounds.outWidth > 8000 || bounds.outHeight > 8000
                    || (long) bounds.outWidth * bounds.outHeight > 16_777_216) {
                throw new IllegalStateException("Invalid captured JPEG dimensions");
            }
            BitmapFactory.Options thumbnail = new BitmapFactory.Options();
            thumbnail.inSampleSize = 4;
            Bitmap decoded = BitmapFactory.decodeFile(output.getPath(), thumbnail);
            if (decoded == null) throw new IllegalStateException("Unreadable photo");
            decoded.recycle();
        } finally {
            Files.deleteIfExists(output.toPath());
        }
    }

    private void capture(Context context, File output, boolean cancel) throws Exception {
        Intent intent = new Intent().setClassName(context, "app.peerspec.phone.PhotoCaptureActivity")
                .putExtra("app.peerspec.phone.CAPTURE_FILE", output.getName())
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK | Intent.FLAG_ACTIVITY_CLEAR_TASK);
        Activity app = runner.startActivitySync(intent);
        try {
            long deadline = SystemClock.elapsedRealtime() + 20_000;
            while (!runner.onMain(() -> {
                View shutter = control(app, "Take photo");
                if (!shutter.isEnabled() || !shutter.isShown()) return false;
                View action = cancel ? control(app, "Cancel") : shutter;
                if (!action.performClick()) throw new IllegalStateException("Camera control not clickable");
                return true;
            })) {
                if (SystemClock.elapsedRealtime() > deadline) throw new IllegalStateException("No live camera preview");
                SystemClock.sleep(100);
            }
            deadline = SystemClock.elapsedRealtime() + 20_000;
            while (!runner.onMain(app::isDestroyed)) {
                if (SystemClock.elapsedRealtime() > deadline) throw new IllegalStateException("Capture did not finish");
                SystemClock.sleep(100);
            }
        } finally {
            runner.onMain(() -> {
                if (!app.isFinishing() && !app.isDestroyed()) app.finish();
                return null;
            });
        }
    }

    private static View control(Activity app, String label) {
        ArrayList<View> matches = new ArrayList<>();
        app.getWindow().getDecorView().findViewsWithText(matches, label, View.FIND_VIEWS_WITH_CONTENT_DESCRIPTION);
        if (matches.size() != 1) throw new IllegalStateException("Missing camera control");
        return matches.get(0);
    }
}
