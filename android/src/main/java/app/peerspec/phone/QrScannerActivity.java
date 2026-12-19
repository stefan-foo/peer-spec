package app.peerspec.phone;

import android.Manifest;
import android.app.Activity;
import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.content.res.Configuration;
import android.graphics.Canvas;
import android.graphics.ImageFormat;
import android.graphics.Insets;
import android.graphics.Matrix;
import android.graphics.Paint;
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
import android.os.Bundle;
import android.os.Handler;
import android.os.HandlerThread;
import android.os.Looper;
import android.os.SystemClock;
import android.net.Uri;
import android.provider.Settings;
import android.util.Size;
import android.view.Gravity;
import android.view.Surface;
import android.view.TextureView;
import android.view.View;
import android.view.ViewGroup;
import android.view.Window;
import android.view.WindowInsets;
import android.view.WindowInsetsController;
import android.widget.Button;
import android.widget.FrameLayout;
import android.widget.LinearLayout;
import android.widget.TextView;

import com.google.zxing.ReaderException;

import java.nio.ByteBuffer;
import java.util.Arrays;

/** Private, foreground-only camera view that returns the first strict nearby QR payload. */
public final class QrScannerActivity extends Activity implements TextureView.SurfaceTextureListener {
    static final String RESULT_QR = "app.peerspec.phone.NEARBY_QR";
    private static final int CAMERA_PERMISSION = 1;
    private static final long FRAME_INTERVAL_MS = 200;

    private final Handler main = new Handler(Looper.getMainLooper());
    private TextureView preview;
    private TextView message;
    private Button retry;
    private CameraSession camera;
    private boolean resumed;
    private boolean permissionAsked;
    private boolean resultSent;

    @Override protected void attachBaseContext(Context base) {
        super.attachBaseContext(base);
        PhoneTheme.attach(this, base);
    }

    @Override public void onCreate(Bundle state) {
        super.onCreate(state);
        if (getActionBar() != null) getActionBar().hide();
        applyWindowAppearance();
        permissionAsked = state != null && state.getBoolean("permission_asked");

        LinearLayout root = new LinearLayout(this);
        root.setOrientation(LinearLayout.VERTICAL);
        root.setBackgroundColor(surfaceColor());
        int padding = dp(16);
        root.setPadding(padding, padding, padding, padding);
        root.setOnApplyWindowInsetsListener((view, insets) -> {
            Insets bars = android.os.Build.VERSION.SDK_INT >= 30
                    ? insets.getInsets(WindowInsets.Type.systemBars() | WindowInsets.Type.displayCutout())
                    : insets.getSystemWindowInsets();
            view.setPadding(padding + bars.left, padding + bars.top,
                    padding + bars.right, padding + bars.bottom);
            return insets;
        });
        TextView title = new TextView(this);
        title.setText("Scan QR code");
        title.setTextColor(getColor(R.color.phone_text));
        title.setTextSize(20);
        title.setGravity(Gravity.CENTER_VERTICAL);
        title.setMinHeight(dp(48));
        root.addView(title, new LinearLayout.LayoutParams(-1, -2));

        message = new TextView(this);
        message.setText("Point your camera at the code on your PC.");
        message.setTextColor(getColor(R.color.phone_text_secondary));
        message.setTextSize(16);
        message.setPadding(0, dp(8), 0, dp(16));
        message.setAccessibilityLiveRegion(View.ACCESSIBILITY_LIVE_REGION_POLITE);
        root.addView(message, new LinearLayout.LayoutParams(-1, -2));

        FrameLayout viewfinder = new FrameLayout(this);
        viewfinder.setBackgroundColor(0xff101214);
        preview = new TextureView(this);
        preview.setSurfaceTextureListener(this);
        viewfinder.addView(preview, new FrameLayout.LayoutParams(-1, -1));
        ScanGuide guide = new ScanGuide(this);
        viewfinder.addView(guide, new FrameLayout.LayoutParams(-1, -1));
        root.addView(viewfinder, new LinearLayout.LayoutParams(-1, 0, 1f));

        retry = new Button(this);
        retry.setText("Try camera again");
        retry.setAllCaps(false);
        retry.setVisibility(View.GONE);
        retry.setOnClickListener(view -> startCamera());
        retry.setMinWidth(dp(96));
        retry.setMinHeight(dp(48));
        LinearLayout.LayoutParams retryLayout = new LinearLayout.LayoutParams(-2, -2);
        retryLayout.gravity = Gravity.CENTER_HORIZONTAL;
        root.addView(retry, retryLayout);
        Button cancel = new Button(this);
        cancel.setText("Cancel");
        cancel.setAllCaps(false);
        cancel.setOnClickListener(view -> finish());
        cancel.setMinWidth(dp(96));
        cancel.setMinHeight(dp(48));
        LinearLayout.LayoutParams cancelLayout = new LinearLayout.LayoutParams(-2, -2);
        cancelLayout.gravity = Gravity.CENTER_HORIZONTAL;
        root.addView(cancel, cancelLayout);
        setContentView(root);
    }

    @Override protected void onSaveInstanceState(Bundle state) {
        state.putBoolean("permission_asked", permissionAsked);
        super.onSaveInstanceState(state);
    }

    @Override protected void onResume() {
        super.onResume();
        resumed = true;
        if (checkSelfPermission(Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED) {
            startCamera();
        } else if (!permissionAsked) {
            requestCameraPermission();
        } else {
            showPermissionDenied();
        }
    }

    @Override protected void onPause() {
        resumed = false;
        closeCamera();
        super.onPause();
    }

    @Override public void onRequestPermissionsResult(int requestCode, String[] permissions, int[] grants) {
        super.onRequestPermissionsResult(requestCode, permissions, grants);
        if (requestCode != CAMERA_PERMISSION) return;
        if (grants.length == 1 && grants[0] == PackageManager.PERMISSION_GRANTED) {
            retry.setVisibility(View.GONE);
            startCamera();
        } else {
            showPermissionDenied();
        }
    }

    private void requestCameraPermission() {
        permissionAsked = true;
        requestPermissions(new String[]{Manifest.permission.CAMERA}, CAMERA_PERMISSION);
    }

    private void startCamera() {
        if (!resumed || resultSent || !preview.isAvailable() || camera != null
                || checkSelfPermission(Manifest.permission.CAMERA) != PackageManager.PERMISSION_GRANTED) return;
        camera = new CameraSession();
        camera.open();
    }

    private void closeCamera() {
        CameraSession current = camera;
        camera = null;
        if (current != null) current.close();
    }

    private void showCameraFailure(String text) {
        message.setText(text);
        retry.setText("Try camera again");
        retry.setOnClickListener(view -> {
            retry.setVisibility(View.GONE);
            startCamera();
        });
        retry.setVisibility(View.VISIBLE);
    }

    private void showPermissionDenied() {
        boolean canAsk = shouldShowRequestPermissionRationale(Manifest.permission.CAMERA);
        message.setText(canAsk ? "Allow camera access to scan a code."
                : "Camera access is off. Open app settings to allow it.");
        retry.setText(canAsk ? "Allow camera" : "Open app settings");
        retry.setOnClickListener(view -> {
            if (canAsk) {
                requestCameraPermission();
            } else {
                Intent settings = new Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS,
                        Uri.parse("package:" + getPackageName()));
                startActivity(settings);
            }
        });
        retry.setVisibility(View.VISIBLE);
    }

    private void cameraFailed(CameraSession session) {
        if (camera != session || !resumed || resultSent) return;
        closeCamera();
        showCameraFailure("Camera is unavailable. Close other camera apps or try again.");
    }

    private void scanned(CameraSession session, String value) {
        if (camera != session || !resumed || resultSent) return;
        try {
            NearbyQrInvite.parse(value);
        } catch (IllegalArgumentException error) {
            message.setText("Scan the nearby QR code in PeerSpec on your PC.");
            return;
        }
        resultSent = true;
        Intent result = new Intent();
        result.putExtra(RESULT_QR, value);
        setResult(RESULT_OK, result);
        finish();
    }

    @Override public void onSurfaceTextureAvailable(SurfaceTexture texture, int width, int height) {
        startCamera();
    }

    @Override public void onSurfaceTextureSizeChanged(SurfaceTexture texture, int width, int height) {
        if (camera != null) camera.updatePreviewTransform();
    }

    @Override public boolean onSurfaceTextureDestroyed(SurfaceTexture texture) {
        closeCamera();
        return true;
    }

    @Override public void onSurfaceTextureUpdated(SurfaceTexture texture) {}

    private int dp(int value) {
        return Math.round(value * getResources().getDisplayMetrics().density);
    }

    private int surfaceColor() {
        int night = getResources().getConfiguration().uiMode & Configuration.UI_MODE_NIGHT_MASK;
        return night == Configuration.UI_MODE_NIGHT_YES ? 0xff17181b : 0xfffafafc;
    }

    private void applyWindowAppearance() {
        Window window = getWindow();
        window.setStatusBarColor(surfaceColor());
        window.setNavigationBarColor(surfaceColor());
        window.setStatusBarContrastEnforced(false);
        window.setNavigationBarContrastEnforced(false);
        if (android.os.Build.VERSION.SDK_INT >= 30 && window.getInsetsController() != null) {
            int mask = WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS
                    | WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS;
            int night = getResources().getConfiguration().uiMode & Configuration.UI_MODE_NIGHT_MASK;
            window.getInsetsController().setSystemBarsAppearance(
                    night == Configuration.UI_MODE_NIGHT_YES ? 0 : mask, mask);
        } else {
            int flags = window.getDecorView().getSystemUiVisibility();
            flags &= ~(View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR | View.SYSTEM_UI_FLAG_LIGHT_NAVIGATION_BAR);
            int night = getResources().getConfiguration().uiMode & Configuration.UI_MODE_NIGHT_MASK;
            if (night != Configuration.UI_MODE_NIGHT_YES) {
                flags |= View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR | View.SYSTEM_UI_FLAG_LIGHT_NAVIGATION_BAR;
            }
            window.getDecorView().setSystemUiVisibility(flags);
        }
    }

    /** Resize-safe, decorative corners that leave the camera image unobscured. */
    private static final class ScanGuide extends View {
        private final Paint stroke = new Paint(Paint.ANTI_ALIAS_FLAG);

        ScanGuide(Context context) {
            super(context);
            stroke.setColor(context.getColor(R.color.phone_accent));
            stroke.setStyle(Paint.Style.STROKE);
            stroke.setStrokeWidth(context.getResources().getDisplayMetrics().density * 3);
            stroke.setStrokeCap(Paint.Cap.ROUND);
            setImportantForAccessibility(IMPORTANT_FOR_ACCESSIBILITY_NO);
        }

        @Override protected void onDraw(Canvas canvas) {
            super.onDraw(canvas);
            float side = Math.min(getWidth(), getHeight()) * 0.7f;
            float left = (getWidth() - side) / 2f;
            float top = (getHeight() - side) / 2f;
            float right = left + side;
            float bottom = top + side;
            float segment = side * 0.16f;
            canvas.drawLine(left, top + segment, left, top, stroke);
            canvas.drawLine(left, top, left + segment, top, stroke);
            canvas.drawLine(right - segment, top, right, top, stroke);
            canvas.drawLine(right, top, right, top + segment, stroke);
            canvas.drawLine(left, bottom - segment, left, bottom, stroke);
            canvas.drawLine(left, bottom, left + segment, bottom, stroke);
            canvas.drawLine(right - segment, bottom, right, bottom, stroke);
            canvas.drawLine(right, bottom - segment, right, bottom, stroke);
        }
    }

    /** One camera opening owns its worker, decoder, preview surface and image queue. */
    private final class CameraSession {
        private final HandlerThread thread = new HandlerThread("Peer Spec QR camera");
        private final NearbyQrDecoder decoder = new NearbyQrDecoder();
        private Handler worker;
        private CameraDevice device;
        private CameraCaptureSession capture;
        private ImageReader images;
        private Surface previewSurface;
        private CameraCharacteristics characteristics;
        private Size streamSize;
        private volatile boolean closed;
        private boolean accepted;
        private boolean previewShown;
        private long lastFrame;

        void open() {
            thread.start();
            worker = new Handler(thread.getLooper());
            worker.post(this::openOnWorker);
        }

        private void openOnWorker() {
            try {
                CameraManager manager = getSystemService(CameraManager.class);
                if (manager == null || closed) throw new CameraAccessException(CameraAccessException.CAMERA_ERROR);
                String chosen = null;
                for (String id : manager.getCameraIdList()) {
                    CameraCharacteristics candidate = manager.getCameraCharacteristics(id);
                    Integer facing = candidate.get(CameraCharacteristics.LENS_FACING);
                    if (facing != null && facing == CameraCharacteristics.LENS_FACING_BACK) {
                        chosen = id;
                        characteristics = candidate;
                        break;
                    }
                }
                if (chosen == null) throw new CameraAccessException(CameraAccessException.CAMERA_ERROR);
                StreamConfigurationMap streams = characteristics.get(
                        CameraCharacteristics.SCALER_STREAM_CONFIGURATION_MAP);
                streamSize = streams == null ? null : chooseSize(
                        streams.getOutputSizes(ImageFormat.YUV_420_888),
                        streams.getOutputSizes(SurfaceTexture.class));
                if (streamSize == null) throw new CameraAccessException(CameraAccessException.CAMERA_ERROR);
                SurfaceTexture texture = preview.getSurfaceTexture();
                if (texture == null || closed) {
                    if (!closed) main.post(() -> cameraFailed(this));
                    return;
                }
                texture.setDefaultBufferSize(streamSize.getWidth(), streamSize.getHeight());
                previewSurface = new Surface(texture);
                images = ImageReader.newInstance(streamSize.getWidth(), streamSize.getHeight(),
                        ImageFormat.YUV_420_888, 2);
                images.setOnImageAvailableListener(this::decodeFrame, worker);
                updatePreviewTransform();
                manager.openCamera(chosen, new CameraDevice.StateCallback() {
                    @Override public void onOpened(CameraDevice cameraDevice) {
                        if (closed) { cameraDevice.close(); return; }
                        device = cameraDevice;
                        startPreview();
                    }
                    @Override public void onDisconnected(CameraDevice cameraDevice) {
                        cameraDevice.close();
                        main.post(() -> cameraFailed(CameraSession.this));
                    }
                    @Override public void onError(CameraDevice cameraDevice, int error) {
                        cameraDevice.close();
                        main.post(() -> cameraFailed(CameraSession.this));
                    }
                }, worker);
            } catch (CameraAccessException | SecurityException | IllegalArgumentException error) {
                main.post(() -> cameraFailed(this));
            }
        }

        private void startPreview() {
            try {
                device.createCaptureSession(Arrays.asList(previewSurface, images.getSurface()),
                        new CameraCaptureSession.StateCallback() {
                            @Override public void onConfigured(CameraCaptureSession session) {
                                if (closed) { session.close(); return; }
                                capture = session;
                                try {
                                    CaptureRequest.Builder request = device.createCaptureRequest(
                                            CameraDevice.TEMPLATE_PREVIEW);
                                    request.addTarget(previewSurface);
                                    request.addTarget(images.getSurface());
                                    request.set(CaptureRequest.CONTROL_AF_MODE,
                                            CaptureRequest.CONTROL_AF_MODE_CONTINUOUS_PICTURE);
                                    session.setRepeatingRequest(request.build(), null, worker);
                                } catch (CameraAccessException | IllegalStateException error) {
                                    main.post(() -> cameraFailed(CameraSession.this));
                                }
                            }
                            @Override public void onConfigureFailed(CameraCaptureSession session) {
                                session.close();
                                main.post(() -> cameraFailed(CameraSession.this));
                            }
                        }, worker);
            } catch (CameraAccessException | IllegalArgumentException | IllegalStateException error) {
                main.post(() -> cameraFailed(this));
            }
        }

        private void decodeFrame(ImageReader reader) {
            Image image = null;
            try {
                image = reader.acquireLatestImage();
                if (image == null || closed || accepted) return;
                if (!previewShown) {
                    previewShown = true;
                    main.post(() -> {
                        if (camera == this && resumed) {
                            message.setText("Point your camera at the code on your PC.");
                            retry.setVisibility(View.GONE);
                        }
                    });
                }
                long now = SystemClock.elapsedRealtime();
                if (now - lastFrame < FRAME_INTERVAL_MS) return;
                lastFrame = now;
                byte[] luminance = luma(image);
                String text = decoder.decode(luminance, image.getWidth(), image.getHeight());
                try {
                    NearbyQrInvite.parse(text);
                    accepted = true;
                } catch (IllegalArgumentException invalid) {
                    main.post(() -> {
                        if (camera == this && resumed) {
                            message.setText("Scan the nearby QR code in PeerSpec on your PC.");
                        }
                    });
                    return;
                }
                main.post(() -> scanned(this, text));
            } catch (ReaderException ignored) {
                // Most preview frames contain no complete QR code.
            } catch (IllegalStateException error) {
                if (!closed) main.post(() -> cameraFailed(this));
            } finally {
                if (image != null) image.close();
            }
        }

        private byte[] luma(Image image) {
            int width = image.getWidth();
            int height = image.getHeight();
            Image.Plane plane = image.getPlanes()[0];
            ByteBuffer pixels = plane.getBuffer();
            int stride = plane.getRowStride();
            int pixelStride = plane.getPixelStride();
            byte[] grayscale = new byte[width * height];
            int offset = pixels.position();
            long lastPixel = offset + (long) (height - 1) * stride
                    + (long) (width - 1) * pixelStride;
            if (lastPixel >= pixels.limit()) throw new IllegalStateException("Invalid camera image plane");
            for (int y = 0; y < height; y++) {
                for (int x = 0; x < width; x++) {
                    grayscale[y * width + x] = pixels.get(offset + y * stride + x * pixelStride);
                }
            }
            return grayscale;
        }

        void updatePreviewTransform() {
            Size size = streamSize;
            CameraCharacteristics cameraInfo = characteristics;
            if (size == null || cameraInfo == null) return;
            main.post(() -> {
                if (camera != this || closed || !preview.isAvailable()) return;
                int viewWidth = preview.getWidth();
                int viewHeight = preview.getHeight();
                if (viewWidth == 0 || viewHeight == 0) return;
                int displayDegrees = getWindowManager().getDefaultDisplay().getRotation() * 90;
                Integer sensor = cameraInfo.get(CameraCharacteristics.SENSOR_ORIENTATION);
                int sensorDegrees = sensor == null ? 0 : sensor;
                // TextureView already compensates for sensor orientation. Undo its non-uniform
                // buffer-to-view scaling, then compensate display rotation around the view center.
                // See Android's resizable Camera2 preview guidance.
                boolean axesSwapped = (sensorDegrees + displayDegrees) % 180 != 0;
                boolean naturalAxesSwapped = sensorDegrees % 180 == 0;
                float scaleX = viewWidth / (float) (
                        naturalAxesSwapped == axesSwapped ? size.getWidth() : size.getHeight());
                float scaleY = viewHeight / (float) (
                        naturalAxesSwapped == axesSwapped ? size.getHeight() : size.getWidth());
                float fit = Math.min(scaleX, scaleY);
                float centerX = viewWidth / 2f;
                float centerY = viewHeight / 2f;
                Matrix transform = new Matrix();
                if (axesSwapped) {
                    transform.setScale(fit / scaleX, fit / scaleY, centerX, centerY);
                } else {
                    transform.setScale(viewHeight / (float) viewWidth * fit / scaleY,
                            viewWidth / (float) viewHeight * fit / scaleX, centerX, centerY);
                }
                transform.postRotate(-displayDegrees, centerX, centerY);
                preview.setTransform(transform);
            });
        }

        void close() {
            closed = true;
            if (worker != null) worker.post(() -> {
                if (capture != null) capture.close();
                if (device != null) device.close();
                if (images != null) images.close();
                if (previewSurface != null) previewSurface.release();
                thread.quitSafely();
            });
        }
    }

    private static Size chooseSize(Size[] grayscale, Size[] preview) {
        if (grayscale == null || preview == null) return null;
        Size best = null;
        long distance = Long.MAX_VALUE;
        for (Size size : grayscale) {
            int width = size.getWidth();
            int height = size.getHeight();
            if (width > 1280 || height > 720 || width < 320 || height < 240
                    || !Arrays.asList(preview).contains(size)) continue;
            long candidate = Math.abs((long) width * height - 640L * 480L);
            if (candidate < distance) {
                best = size;
                distance = candidate;
            }
        }
        return best;
    }
}
