package app.peerspec.phone;

import android.Manifest;
import android.app.Activity;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.graphics.Color;
import android.graphics.ImageFormat;
import android.graphics.Insets;
import android.graphics.Matrix;
import android.graphics.SurfaceTexture;
import android.hardware.camera2.CameraAccessException;
import android.hardware.camera2.CameraCaptureSession;
import android.hardware.camera2.CameraCharacteristics;
import android.hardware.camera2.CameraDevice;
import android.hardware.camera2.CameraManager;
import android.hardware.camera2.CaptureRequest;
import android.hardware.camera2.params.StreamConfigurationMap;
import android.media.Image;
import android.media.ImageReader;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.provider.Settings;
import android.util.Size;
import android.view.Gravity;
import android.view.Surface;
import android.view.TextureView;
import android.view.View;
import android.view.WindowInsets;
import android.widget.Button;
import android.widget.ImageButton;
import android.widget.LinearLayout;
import android.widget.TextView;

import java.io.File;
import java.io.IOException;
import java.nio.ByteBuffer;
import java.nio.file.Files;
import java.nio.file.LinkOption;
import java.nio.file.StandardCopyOption;
import java.util.Arrays;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

/** A foreground-only still camera. The composer owns the preallocated private destination
 * and imports it only after this activity successfully publishes a complete JPEG. */
public final class PhotoCaptureActivity extends Activity implements TextureView.SurfaceTextureListener {
    static final String EXTRA_FILE = "app.peerspec.phone.CAPTURE_FILE";
    private static final int CAMERA_PERMISSION = 1;
    private final Handler main = new Handler(Looper.getMainLooper());
    private final ExecutorService writer = Executors.newSingleThreadExecutor();
    private File output;
    private TextureView preview;
    private TextView status;
    private ImageButton shutter;
    private Button retry;
    private Capture current;
    private boolean resumed;
    private boolean asked;

    @Override protected void onCreate(Bundle state) {
        super.onCreate(state);
        String leaf = getIntent().getStringExtra(EXTRA_FILE);
        if (leaf == null || !leaf.matches("capture-[0-9]+[.]jpg")) {
            finish();
            return;
        }
        output = new File(getCacheDir(), leaf);
        if (!Files.isRegularFile(output.toPath(), LinkOption.NOFOLLOW_LINKS) || output.length() != 0) {
            finish();
            return;
        }
        asked = state != null && state.getBoolean("asked");
        LinearLayout root = new LinearLayout(this);
        root.setOrientation(LinearLayout.VERTICAL);
        root.setGravity(Gravity.CENTER_HORIZONTAL);
        root.setBackgroundColor(Color.BLACK);
        root.setOnApplyWindowInsetsListener((v, insets) -> {
            Insets bars = Build.VERSION.SDK_INT >= 30
                    ? insets.getInsets(WindowInsets.Type.systemBars() | WindowInsets.Type.displayCutout())
                    : insets.getSystemWindowInsets();
            v.setPadding(bars.left, bars.top, bars.right, bars.bottom);
            return insets;
        });
        LinearLayout header = new LinearLayout(this);
        header.setGravity(Gravity.CENTER_VERTICAL);
        PhoneIconButton back = new PhoneIconButton(this, PhoneIconButton.Kind.BACK, "Cancel", Color.WHITE);
        back.setOnClickListener(v -> finish());
        header.addView(back, dp(48), dp(48));
        TextView title = new TextView(this);
        title.setText("Take a photo");
        title.setTextSize(18);
        title.setTextColor(Color.WHITE);
        title.setAccessibilityHeading(true);
        header.addView(title);
        root.addView(header, -1, -2);
        preview = new TextureView(this);
        preview.setSurfaceTextureListener(this);
        preview.setOpaque(false);
        root.addView(preview, new LinearLayout.LayoutParams(-1, 0, 1));
        status = new TextView(this);
        status.setTextSize(16);
        status.setGravity(Gravity.CENTER);
        status.setPadding(dp(16), dp(8), dp(16), dp(8));
        status.setTextColor(Color.WHITE);
        status.setAccessibilityLiveRegion(View.ACCESSIBILITY_LIVE_REGION_POLITE);
        root.addView(status, -1, -2);
        retry = new Button(this);
        retry.setAllCaps(false);
        retry.setMinHeight(dp(48));
        retry.setVisibility(View.GONE);
        root.addView(retry);
        shutter = new ImageButton(this);
        shutter.setBackgroundResource(R.drawable.photo_shutter);
        shutter.setContentDescription("Take photo");
        shutter.setTooltipText("Take photo");
        shutter.setOnClickListener(v -> {
            if (current != null && shutter.isEnabled()) current.takePhoto();
        });
        LinearLayout.LayoutParams size = new LinearLayout.LayoutParams(dp(72), dp(72));
        size.topMargin = size.bottomMargin = dp(12);
        root.addView(shutter, size);
        enableShutter(false);
        setContentView(root);
    }

    private int dp(int value) { return Math.round(value * getResources().getDisplayMetrics().density); }

    private void enableShutter(boolean enabled) {
        shutter.setEnabled(enabled);
        shutter.setAlpha(enabled ? 1f : 0.4f);
    }

    @Override protected void onSaveInstanceState(Bundle state) {
        state.putBoolean("asked", asked);
        super.onSaveInstanceState(state);
    }

    @Override protected void onResume() {
        super.onResume();
        resumed = true;
        if (isFinishing()) return;
        if (checkSelfPermission(Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED) {
            openCamera();
        } else if (!asked) {
            askPermission();
        } else {
            permissionDenied();
        }
    }

    private void askPermission() {
        asked = true;
        requestPermissions(new String[]{Manifest.permission.CAMERA}, CAMERA_PERMISSION);
    }

    @Override public void onRequestPermissionsResult(int code, String[] permissions, int[] grants) {
        super.onRequestPermissionsResult(code, permissions, grants);
        if (code != CAMERA_PERMISSION || isFinishing()) return;
        if (grants.length == 1 && grants[0] == PackageManager.PERMISSION_GRANTED) openCamera();
        else permissionDenied();
    }

    private void permissionDenied() {
        boolean askAgain = shouldShowRequestPermissionRationale(Manifest.permission.CAMERA);
        status.setText("Allow camera access to take a photo.");
        retry.setText(askAgain ? "Allow camera" : "Open app settings");
        retry.setOnClickListener(v -> {
            if (askAgain) askPermission();
            else startActivity(new Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS,
                    Uri.parse("package:" + getPackageName())));
        });
        retry.setVisibility(View.VISIBLE);
    }

    @Override protected void onPause() {
        resumed = false;
        closeCamera();
        super.onPause();
    }

    @Override protected void onDestroy() {
        writer.shutdown();
        super.onDestroy();
    }

    private void openCamera() {
        if (!resumed || isFinishing() || current != null || !preview.isAvailable()
                || checkSelfPermission(Manifest.permission.CAMERA) != PackageManager.PERMISSION_GRANTED) return;
        retry.setVisibility(View.GONE);
        status.setText("Starting camera…");
        current = new Capture();
        current.open();
    }

    private void closeCamera() {
        Capture capture = current;
        current = null;
        if (capture == null) return;
        enableShutter(false);
        main.removeCallbacksAndMessages(capture);
        if (capture.session != null) capture.session.close();
        if (capture.device != null) capture.device.close();
        if (capture.reader != null) capture.reader.close();
        if (capture.surface != null) capture.surface.release();
    }

    @Override public void onSurfaceTextureAvailable(SurfaceTexture texture, int width, int height) {
        openCamera();
    }

    @Override public void onSurfaceTextureSizeChanged(SurfaceTexture texture, int width, int height) {
        if (current != null) current.transform();
    }

    @Override public boolean onSurfaceTextureDestroyed(SurfaceTexture texture) {
        closeCamera();
        return true;
    }

    @Override public void onSurfaceTextureUpdated(SurfaceTexture texture) {
        if (current == null || current.session == null || current.taking) return;
        if (current.display != displayDegrees()) current.transform();
        if (!shutter.isEnabled()) {
            main.removeCallbacksAndMessages(current);
            status.setText("");
            enableShutter(true);
        }
    }

    private int displayDegrees() {
        return getWindowManager().getDefaultDisplay().getRotation() * 90;
    }

    /** Main-thread callbacks belong to one opening. A paused, cancelled or replaced session
     * cannot enable the shutter, publish a file or finish a subsequent capture. */
    private final class Capture extends CameraDevice.StateCallback {
        private CameraDevice device;
        private CameraCaptureSession session;
        private Surface surface;
        private ImageReader reader;
        private Size stream;
        private boolean front;
        private int sensor;
        private int display;
        private boolean taking;

        void open() {
            main.postDelayed(this::unavailable, this, 15_000);
            try {
                CameraManager manager = getSystemService(CameraManager.class);
                if (manager != null) {
                    String[] ids = manager.getCameraIdList();
                    for (int facing : new int[]{CameraCharacteristics.LENS_FACING_BACK,
                            CameraCharacteristics.LENS_FACING_FRONT}) {
                        for (String id : ids) {
                            CameraCharacteristics info = manager.getCameraCharacteristics(id);
                            if (!Integer.valueOf(facing).equals(info.get(CameraCharacteristics.LENS_FACING))) continue;
                            StreamConfigurationMap map = info.get(CameraCharacteristics.SCALER_STREAM_CONFIGURATION_MAP);
                            Integer angle = info.get(CameraCharacteristics.SENSOR_ORIENTATION);
                            if (map == null || angle == null) continue;
                            Size photo = photoSize(map.getOutputSizes(ImageFormat.JPEG));
                            if (photo == null) continue;
                            stream = previewSize(map.getOutputSizes(SurfaceTexture.class), photo);
                            if (stream == null) continue;
                            front = facing == CameraCharacteristics.LENS_FACING_FRONT;
                            sensor = angle;
                            SurfaceTexture texture = preview.getSurfaceTexture();
                            texture.setDefaultBufferSize(stream.getWidth(), stream.getHeight());
                            surface = new Surface(texture);
                            reader = ImageReader.newInstance(photo.getWidth(), photo.getHeight(), ImageFormat.JPEG, 2);
                            reader.setOnImageAvailableListener(this::receive, main);
                            transform();
                            manager.openCamera(id, this, main);
                            return;
                        }
                    }
                }
                fail("No camera is available for photos on this device.");
            } catch (CameraAccessException | SecurityException | IllegalArgumentException | IllegalStateException error) {
                unavailable();
            }
        }

        void transform() {
            if (stream == null || preview.getWidth() == 0 || preview.getHeight() == 0) return;
            display = displayDegrees();
            float w = preview.getWidth(), h = preview.getHeight();
            // TextureView compensates for sensor orientation, stretching the buffer to the view.
            // Fit the entire preview into the rotated viewport before undoing display rotation.
            float naturalW = sensor % 180 == 0 ? stream.getWidth() : stream.getHeight();
            float naturalH = sensor % 180 == 0 ? stream.getHeight() : stream.getWidth();
            float fit = display % 180 == 0 ? Math.min(w / naturalW, h / naturalH)
                    : Math.min(h / naturalW, w / naturalH);
            Matrix transform = new Matrix();
            transform.setScale(naturalW * fit / w, naturalH * fit / h, w / 2, h / 2);
            transform.postRotate(-display, w / 2, h / 2);
            preview.setTransform(transform);
        }

        @Override public void onOpened(CameraDevice opened) {
            if (current != this) { opened.close(); return; }
            device = opened;
            try {
                device.createCaptureSession(Arrays.asList(surface, reader.getSurface()),
                        new CameraCaptureSession.StateCallback() {
                            @Override public void onConfigured(CameraCaptureSession ready) {
                                if (current != Capture.this) { ready.close(); return; }
                                session = ready;
                                try {
                                    CaptureRequest.Builder request = device.createCaptureRequest(CameraDevice.TEMPLATE_PREVIEW);
                                    request.addTarget(surface);
                                    session.setRepeatingRequest(request.build(), null, main);
                                } catch (CameraAccessException | IllegalStateException | IllegalArgumentException error) {
                                    unavailable();
                                }
                            }
                            @Override public void onConfigureFailed(CameraCaptureSession failed) {
                                failed.close();
                                unavailable();
                            }
                        }, main);
            } catch (CameraAccessException | IllegalStateException | IllegalArgumentException error) {
                unavailable();
            }
        }

        @Override public void onDisconnected(CameraDevice camera) { camera.close(); unavailable(); }
        @Override public void onError(CameraDevice camera, int error) { camera.close(); unavailable(); }

        void takePhoto() {
            taking = true;
            enableShutter(false);
            status.setText("Taking photo…");
            main.postDelayed(this::unavailable, this, 15_000);
            try {
                CaptureRequest.Builder request = device.createCaptureRequest(CameraDevice.TEMPLATE_STILL_CAPTURE);
                request.addTarget(reader.getSurface());
                int rotation = displayDegrees();
                request.set(CaptureRequest.JPEG_ORIENTATION, (sensor + (front ? rotation : -rotation) + 360) % 360);
                request.set(CaptureRequest.JPEG_QUALITY, (byte) 92);
                session.capture(request.build(), null, main);
            } catch (CameraAccessException | IllegalStateException | IllegalArgumentException error) {
                unavailable();
            }
        }

        void receive(ImageReader source) {
            if (current != this || !taking) return;
            try (Image image = source.acquireNextImage()) {
                if (image == null) return;
                ByteBuffer buffer = image.getPlanes()[0].getBuffer();
                if (buffer.remaining() > ReaderImageData.MAX_BYTES) {
                    fail("The photo exceeds 8 MiB. Choose a smaller image instead.");
                    return;
                }
                if (!buffer.hasRemaining()) { unavailable(); return; }
                byte[] bytes = new byte[buffer.remaining()];
                buffer.get(bytes);
                writer.execute(() -> save(bytes));
            } catch (IllegalStateException error) {
                unavailable();
            }
        }

        private void save(byte[] jpeg) {
            File partial = null;
            try {
                partial = File.createTempFile("capture-", ".part", getCacheDir());
                Files.write(partial.toPath(), jpeg);
                File ready = partial;
                main.post(() -> publish(ready));
            } catch (IOException error) {
                if (partial != null && !partial.delete()) partial.deleteOnExit();
                main.post(() -> fail("Couldn’t save the photo. Check available storage and try again."));
            }
        }

        private void publish(File ready) {
            try {
                if (current != this || isFinishing()) {
                    Files.deleteIfExists(ready.toPath());
                    return;
                }
                Files.move(ready.toPath(), output.toPath(), StandardCopyOption.ATOMIC_MOVE);
                setResult(RESULT_OK);
                finish();
            } catch (IOException error) {
                if (!ready.delete()) ready.deleteOnExit();
                fail("Couldn’t save the photo. Check available storage and try again.");
            }
        }

        private void unavailable() { fail("Camera unavailable. Close other camera apps and try again."); }
        private void fail(String reason) {
            if (current != this || isFinishing()) return;
            closeCamera();
            status.setText(reason);
            retry.setText("Try camera again");
            retry.setOnClickListener(v -> openCamera());
            retry.setVisibility(View.VISIBLE);
        }
    }

    private static Size photoSize(Size[] sizes) {
        if (sizes == null) return null;
        // Preserve detail for the composer's 2,048 px copy without allocating full sensor resolution.
        Size best = null;
        long distance = Long.MAX_VALUE;
        for (Size size : sizes) {
            int w = size.getWidth(), h = size.getHeight();
            if (!ReaderImageData.validDimensions(w, h) || w > 8000 || h > 8000) continue;
            long difference = Math.abs((long) w * h - 4_000_000);
            if (difference < distance) { best = size; distance = difference; }
        }
        return best;
    }

    private static Size previewSize(Size[] sizes, Size photo) {
        if (sizes == null) return null;
        Size best = null;
        double difference = Double.MAX_VALUE;
        for (Size size : sizes) {
            if (size.getWidth() > 1920 || size.getHeight() > 1080) continue;
            double ratio = Math.abs((double) size.getWidth() / size.getHeight()
                    - (double) photo.getWidth() / photo.getHeight());
            if (ratio < difference || ratio == difference && size.getWidth() > best.getWidth()) {
                best = size;
                difference = ratio;
            }
        }
        return best;
    }
}
