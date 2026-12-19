package app.peerspec.phone.fixture;

import android.app.Activity;
import android.app.AlertDialog;
import android.app.Dialog;
import android.content.ClipData;
import android.content.ContentValues;
import android.content.Intent;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.graphics.Canvas;
import android.graphics.Color;
import android.graphics.Paint;
import android.net.Uri;
import android.os.SystemClock;
import android.provider.MediaStore;
import android.view.View;
import android.view.ViewGroup;
import android.widget.EditText;
import android.widget.ImageView;

import org.json.JSONArray;
import org.json.JSONObject;

import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Method;
import java.lang.reflect.Proxy;
import java.nio.charset.StandardCharsets;
import java.security.MessageDigest;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Base64;
import java.util.List;
import java.util.Random;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.ThreadPoolExecutor;
import java.util.concurrent.atomic.AtomicInteger;

import static app.peerspec.phone.fixture.NearbyRunner.field;

/** Exercise picker, paste and private drafts using generated images without touching the clipboard. */
final class ImageFixture {
    private final NearbyRunner runner;
    private final Activity app;
    private final Object images;

    ImageFixture(NearbyRunner runner, Activity app) throws Exception {
        this.runner = runner;
        this.app = app;
        images = field(app, "composerImages").get(app);
    }

    void run(boolean screenshots) throws Exception {
        ThreadPoolExecutor network = (ThreadPoolExecutor) field(app, "network").get(app);
        CountDownLatch release = new CountDownLatch(1);
        network.submit(() -> { release.await(); return null; });
        List<Uri> generated = new ArrayList<>();
        try {
            var saved = field(app, "saved");
            var endpoint = saved.getType().getDeclaredConstructor(String.class, int.class, String.class);
            endpoint.setAccessible(true);
            runner.onMain(() -> {
                saved.set(app, endpoint.newInstance("192.168.56.1", 37841, "ab".repeat(32)));
                return null;
            });
            String spec = "image-" + java.util.UUID.randomUUID();
            openDraft(spec);
            waitForCount(0);
            cancelPicker();
            Uri first = createImage(generated, true);
            Uri second = createImage(generated, false);
            ClipData selection = imageClip(first);
            selection.addItem(new ClipData.Item(second));
            deliverResult(selection);
            waitForCount(2);
            byte[] sent = encodedDraft(0);
            byte[] other = encodedDraft(1);
            if (Arrays.equals(sent, other)) throw new IllegalStateException("Picker duplicated an image");
            cancelPicker();
            if (!Arrays.equals(sent, encodedDraft(0))) throw new IllegalStateException("Cancel changed an image");
            if (screenshots) capture();
            checkAttachmentMenu(screenshots);
            previewMessage(sent);
            checkPaste(first);
            waitForCount(3);
            if (!Arrays.equals(sent, encodedDraft(2))) throw new IllegalStateException("Paste changed the image");
            removeFromPreview(2);
            waitForCount(2);
            if (android.os.Build.VERSION.SDK_INT >= 31) {
                insertFromKeyboard(second);
                waitForCount(3);
                if (!Arrays.equals(other, encodedDraft(2))) throw new IllegalStateException("Keyboard image changed.");
                removeFromPreview(2);
                waitForCount(2);
            }
            openDraft(spec + "-other");
            waitForCount(0);
            openDraft(spec);
            waitForCount(2);
            if (!Arrays.equals(sent, encodedDraft(0)) || !Arrays.equals(other, encodedDraft(1))) {
                throw new IllegalStateException("Draft bytes or order changed on retry");
            }
            removeFromMenu(0);
            waitForCount(1);
            if (!Arrays.equals(other, encodedDraft(0))) throw new IllegalStateException("Removed the wrong image");
            removeFromPreview(0);
            waitForCount(0);
            runner.onMain(() -> {
                ((EditText) field(app, "composerView").get(app)).setText("");
                return null;
            });
            openDraft(spec);
            waitForCount(0);
            checkBlockedImport(spec, first);
            checkFileDraft(spec, generated, first, sent);
            checkCapture();
            checkResizedImage();
            rejectedInput();
        } finally {
            network.getQueue().clear();
            release.countDown();
            for (Uri image : generated) app.getContentResolver().delete(image, null, null);
        }
    }

    private void checkFileDraft(String spec, List<Uri> generated, Uri photo, byte[] expectedPhoto) throws Exception {
        byte[] text = "Cart, payment and receipt.\n".getBytes(StandardCharsets.UTF_8);
        String name = "Checkout, белешке-" + SystemClock.elapsedRealtime() + ".txt";
        var values = new ContentValues();
        values.put(MediaStore.Downloads.DISPLAY_NAME, name);
        values.put(MediaStore.Downloads.MIME_TYPE, "text/plain");
        values.put(MediaStore.Downloads.IS_PENDING, 1);
        Uri document = app.getContentResolver().insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI, values);
        if (document == null) throw new IOException("Missing generated document");
        generated.add(document);
        try (var output = app.getContentResolver().openOutputStream(document)) {
            output.write(text);
        }
        ClipData selection = new ClipData("Checkout", new String[]{"text/plain", "image/png"},
                new ClipData.Item(document));
        selection.addItem(new ClipData.Item(photo));
        deliverResult("PICK_FILES", selection);
        waitForCount(2);
        openDraft(spec + "-elsewhere");
        waitForCount(0);
        openDraft(spec);
        waitForCount(2);
        runner.onMain(() -> {
            View tile = ((ViewGroup) field(images, "thumbnails").get(images)).getChildAt(0);
            String title = tile.getContentDescription().toString();
            if (!title.contains(name) || !title.contains(android.text.format.Formatter.formatFileSize(app, text.length))) {
                throw new IllegalStateException("File tile lost its name or size");
            }
            Method selected = images.getClass().getDeclaredMethod("selected");
            selected.setAccessible(true);
            List<?> ordered = (List<?>) selected.invoke(images);
            Class<?> part = app.getClassLoader().loadClass("app.peerspec.phone.ChatAttachment");
            Method filename = part.getDeclaredMethod("name");
            Method bytes = part.getDeclaredMethod("bytes");
            filename.setAccessible(true);
            bytes.setAccessible(true);
            if (!name.equals(filename.invoke(ordered.get(0))) || filename.invoke(ordered.get(1)) != null
                    || !Arrays.equals(text, (byte[]) bytes.invoke(ordered.get(0)))) {
                throw new IllegalStateException("Mixed attachment metadata drifted");
            }
            return null;
        });
        if (!Arrays.equals(expectedPhoto, encodedDraft(1))) throw new IllegalStateException("File picker kept raw photo");
        removeFromPreview(0);
        waitForCount(1);
        if (!Arrays.equals(expectedPhoto, encodedDraft(0))) throw new IllegalStateException("Removing file dropped photo");
        removeFromPreview(0);
        waitForCount(0);
    }

    private void checkCapture() throws Exception {
        Method result = app.getClass().getDeclaredMethod("onActivityResult", int.class, int.class, Intent.class);
        result.setAccessible(true);
        int code = field(images, "CAPTURE_IMAGE").getInt(null);
        for (int outcome : new int[]{Activity.RESULT_CANCELED, Activity.RESULT_OK}) {
            File capture = File.createTempFile("capture-", ".jpg", app.getCacheDir());
            Bitmap photo = checkoutScreen(true);
            try (var out = new FileOutputStream(capture)) {
                if (!photo.compress(Bitmap.CompressFormat.JPEG, 95, out)) throw new IOException("Fixture camera failed");
            } finally { photo.recycle(); }
            runner.onMain(() -> {
                field(images, "picking").set(images, field(images, "draft").get(images));
                field(images, "pickerRequest").setInt(images, code);
                field(images, "capture").set(images, capture);
                result.invoke(app, code, outcome, null);
                return null;
            });
            waitForCount(outcome == Activity.RESULT_OK ? 1 : 0);
            ThreadPoolExecutor io = (ThreadPoolExecutor) field(images, "IO").get(null);
            io.submit(() -> {}).get(5, java.util.concurrent.TimeUnit.SECONDS);
            if (capture.exists()) throw new IllegalStateException("Temporary camera file was retained");
        }
        removeFromPreview(0);
        waitForCount(0);
    }

    /** A slow system picker must block only its own draft, including after leaving and returning. */
    private void checkBlockedImport(String spec, Uri picture) throws Exception {
        ThreadPoolExecutor io = (ThreadPoolExecutor) field(images, "IO").get(null);
        CountDownLatch release = new CountDownLatch(1);
        io.submit(() -> { release.await(); return null; });
        try {
            deliverResult(imageClip(picture));
            openDraft(spec + "-other");
            runner.onMain(() -> {
                ((EditText) field(app, "composerView").get(app)).setText("Unrelated text");
                if (!((View) field(app, "sendButton").get(app)).isEnabled()) {
                    throw new IllegalStateException("An unrelated image import disabled text delivery");
                }
                return null;
            });
            openDraft(spec);
            runner.onMain(() -> {
                if (((View) field(app, "sendButton").get(app)).isEnabled()) {
                    throw new IllegalStateException("Send enabled before the draft's own import finished");
                }
                return null;
            });
        } finally {
            release.countDown();
        }
        waitForCount(1);
        removeFromPreview(0);
        waitForCount(0);
    }

    private void openDraft(String spec) throws Exception {
        Method thread = app.getClass().getDeclaredMethod("showThread", String.class, String.class,
                String.class, field(app, "threadListPosition").getType());
        thread.setAccessible(true);
        runner.onMain(() -> {
            thread.invoke(app, spec, "checkout", "Guest checkout", null);
            var connection = field(app, "connectionState");
            var online = connection.getType().getDeclaredField("ONLINE");
            online.setAccessible(true);
            connection.set(app, online.get(null));
            Method status = app.getClass().getDeclaredMethod("setStatus", String.class);
            status.setAccessible(true);
            status.invoke(app, "Connected");
            String[] conversation = {
                    "Allow guest checkout and keep the cart if payment fails.",
                    "I updated the checkout flow and added a test for a declined card. The cart now keeps its items and delivery address.",
                    "What happens after a successful payment?",
                    "The shopper gets a receipt by email. The confirmation screen offers to create an account, but they can skip it."
            };
            JSONArray messages = new JSONArray();
            for (int i = 0; i < conversation.length; i++) {
                messages.put(new JSONObject().put("ordinal", i + 1).put("author", i % 2 == 0 ? "local-human" : "codex:test")
                        .put("text", conversation[i]));
            }
            Class<?> page = field(app, "latestPage").getType();
            var snapshot = page.getDeclaredConstructor(long.class, Long.class, boolean.class);
            snapshot.setAccessible(true);
            Method render = app.getClass().getDeclaredMethod("renderMessages", JSONArray.class, page, boolean.class);
            render.setAccessible(true);
            render.invoke(app, messages, snapshot.newInstance(0L, (long) conversation.length, false), false);
            Method composer = app.getClass().getDeclaredMethod("renderComposer", String.class, String.class);
            composer.setAccessible(true);
            composer.invoke(app, spec, "checkout");
            Object picker = field(app, "modelPicker").get(app);
            Method apply = picker.getClass().getDeclaredMethod("applyOptions", JSONObject.class);
            apply.setAccessible(true);
            apply.invoke(picker, new JSONObject("""
                    {"models":[{"provider":"codex","model_id":"gpt-5.4","label":"GPT-5.4",
                     "efforts":["medium","high"],"default_effort":"medium"}],
                     "selection":{"provider":"codex","model_id":"gpt-5.4","effort":"high"}}
                    """));
            Method update = picker.getClass().getDeclaredMethod("updateButton");
            update.setAccessible(true);
            update.invoke(picker);
            return null;
        });
    }

    private Uri createImage(List<Uri> generated, boolean success) throws IOException {
        var values = new ContentValues();
        values.put(MediaStore.Images.Media.DISPLAY_NAME, "PeerSpec-fixture.png");
        values.put(MediaStore.Images.Media.MIME_TYPE, "image/png");
        values.put(MediaStore.Images.Media.IS_PENDING, 1);
        Uri image = app.getContentResolver().insert(MediaStore.Images.Media.EXTERNAL_CONTENT_URI, values);
        if (image == null) throw new IOException("Missing generated picture");
        generated.add(image);
        Bitmap bitmap = checkoutScreen(success);
        try (var output = app.getContentResolver().openOutputStream(image)) {
            if (!bitmap.compress(Bitmap.CompressFormat.PNG, 100, output)) throw new IOException("Invalid picture");
        } finally { bitmap.recycle(); }
        return image;
    }

    private static Bitmap checkoutScreen(boolean success) {
        Bitmap bitmap = Bitmap.createBitmap(720, 720, Bitmap.Config.ARGB_8888);
        Canvas canvas = new Canvas(bitmap);
        canvas.drawColor(Color.WHITE);
        Paint paint = new Paint(Paint.ANTI_ALIAS_FLAG);
        paint.setColor(Color.rgb(30, 43, 68));
        canvas.drawRect(0, 0, 720, 100, paint);
        paint.setColor(Color.WHITE);
        paint.setTextSize(44);
        canvas.drawText("Checkout", 40, 66, paint);
        paint.setColor(success ? Color.rgb(27, 125, 94) : Color.rgb(184, 55, 63));
        canvas.drawCircle(360, 225, 84, paint);
        paint.setColor(Color.WHITE);
        paint.setStrokeWidth(16);
        if (success) {
            canvas.drawLine(315, 222, 345, 252, paint);
            canvas.drawLine(340, 252, 406, 190, paint);
        } else {
            canvas.drawLine(325, 190, 395, 260, paint);
            canvas.drawLine(325, 260, 395, 190, paint);
        }
        paint.setColor(Color.rgb(30, 43, 68));
        canvas.drawText(success ? "Payment received" : "Payment declined", 172, 384, paint);
        paint.setColor(Color.rgb(47, 89, 188));
        canvas.drawRoundRect(60, 460, 660, 560, 20, 20, paint);
        paint.setColor(Color.WHITE);
        canvas.drawText(success ? "Create account" : "Try another card", 201, 523, paint);
        paint.setColor(Color.rgb(47, 89, 188));
        if (success) canvas.drawText("Skip", 315, 640, paint);
        else canvas.drawText("Back to cart", 236, 640, paint);
        return bitmap;
    }

    private static ClipData imageClip(Uri image) {
        return new ClipData("Checkout", new String[]{"image/png"}, new ClipData.Item(image));
    }

    private void deliverResult(ClipData selection) throws Exception {
        deliverResult("PICK_IMAGE", selection);
    }

    private void deliverResult(String request, ClipData selection) throws Exception {
        Method result = app.getClass().getDeclaredMethod("onActivityResult", int.class, int.class, Intent.class);
        result.setAccessible(true);
        int code = field(images, request).getInt(null);
        runner.onMain(() -> {
            ((EditText) field(app, "composerView").get(app)).setText("Do both payment screens match the requirements?");
            field(images, "picking").set(images, field(images, "draft").get(images));
            field(images, "pickerRequest").setInt(images, code);
            Intent picked = new Intent();
            picked.setClipData(selection);
            result.invoke(app, code, Activity.RESULT_OK, picked);
            if (((View) field(app, "sendButton").get(app)).isEnabled()) {
                throw new IllegalStateException("Send enabled before preparation");
            }
            return null;
        });
    }

    private void cancelPicker() throws Exception {
        Method picked = images.getClass().getDeclaredMethod("picked", int.class, int.class, Intent.class);
        picked.setAccessible(true);
        int code = field(images, "PICK_IMAGE").getInt(null);
        runner.onMain(() -> {
            EditText field = (EditText) field(app, "composerView").get(app);
            if (field.length() == 0) field.setText("Keep this draft");
            String original = field.getText().toString();
            field(images, "picking").set(images, field(images, "draft").get(images));
            field(images, "pickerRequest").setInt(images, code);
            picked.invoke(images, code, Activity.RESULT_CANCELED, null);
            if (!original.contentEquals(field.getText()) || !((View) field(app, "sendButton").get(app)).isEnabled()) {
                throw new IllegalStateException("Cancelling selection changed the draft or prevented delivery");
            }
            return null;
        });
    }

    private void waitForCount(int count) throws Exception {
        long limit = SystemClock.elapsedRealtime() + 8_000;
        while (!runner.onMain(() -> {
            View action = (View) field(images, "attach").get(images);
            return action.isShown() && action.isEnabled() && action.getWidth() > 0
                    && ((ViewGroup) field(images, "thumbnails").get(images)).getChildCount() == count;
        })) {
            if (SystemClock.elapsedRealtime() > limit) throw new IllegalStateException("Expected " + count + " images");
            SystemClock.sleep(30);
        }
        runner.waitForIdleSync();
    }

    private ImageView thumbnail(int index) throws Exception {
        return (ImageView) ((ViewGroup) field(images, "thumbnails").get(images)).getChildAt(index);
    }

    private byte[] encodedDraft(int index) throws Exception {
        Object draft = runner.onMain(() -> {
            ImageView view = thumbnail(index);
            if (!view.isShown() || view.getDrawable() == null || view.getHeight() <= 0
                    || ((View) field(images, "details").get(images)).isShown()) {
                throw new IllegalStateException("Missing preview");
            }
            Method selected = images.getClass().getDeclaredMethod("selected");
            selected.setAccessible(true);
            return ((List<?>) selected.invoke(images)).get(index);
        });
        Method bytes = draft.getClass().getDeclaredMethod("bytes");
        bytes.setAccessible(true);
        return (byte[]) bytes.invoke(draft);
    }

    private void checkPaste(Uri image) throws Exception {
        Method paste = images.getClass().getDeclaredMethod("paste", ClipData.class);
        paste.setAccessible(true);
        ClipData tooMany = imageClip(image);
        for (int i = 1; i < 9; i++) tooMany.addItem(new ClipData.Item(image));
        runner.onMain(() -> {
            if (Boolean.TRUE.equals(paste.invoke(images, ClipData.newPlainText("Text", "Keep typing")))) {
                throw new IllegalStateException("Image paste consumed ordinary text");
            }
            paste.invoke(images, tooMany);
            return null;
        });
        waitForCount(2);
        runner.onMain(() -> {
            if (!((View) field(images, "details").get(images)).isShown()) {
                throw new IllegalStateException("Missing total image count error");
            }
            if (android.os.Build.VERSION.SDK_INT >= 31) {
                EditText editor = (EditText) field(app, "composerView").get(app);
                String before = editor.getText().toString();
                editor.setSelection(before.length());
                editor.performReceiveContent(new android.view.ContentInfo.Builder(
                        ClipData.newPlainText("Text", " More"), android.view.ContentInfo.SOURCE_CLIPBOARD).build());
                if (!(before + " More").contentEquals(editor.getText())) {
                    throw new IllegalStateException("Paste did not insert plain text.");
                }
                editor.setText(before);
                if (editor.performReceiveContent(new android.view.ContentInfo.Builder(
                        imageClip(image), android.view.ContentInfo.SOURCE_CLIPBOARD).build()) != null
                        || !before.contentEquals(editor.getText())) {
                    throw new IllegalStateException("Pasting a photo changed the draft text.");
                }
            } else if (!Boolean.TRUE.equals(paste.invoke(images, imageClip(image)))) {
                throw new IllegalStateException("Image paste was not handled");
            }
            return null;
        });
    }

    private void insertFromKeyboard(Uri image) throws Exception {
        runner.onMain(() -> {
            EditText editor = (EditText) field(app, "composerView").get(app);
            var info = new android.view.inputmethod.EditorInfo();
            var input = editor.onCreateInputConnection(info);
            if (input == null || info.contentMimeTypes == null || !Arrays.asList(info.contentMimeTypes).contains("image/png")) {
                throw new IllegalStateException("The editor did not advertise image support.");
            }
            var content = new android.view.inputmethod.InputContentInfo(image, imageClip(image).getDescription(), null);
            if (!input.commitContent(content, 0, null)) throw new IllegalStateException("Keyboard image refused.");
            return null;
        });
    }

    private void removeFromPreview(int index) throws Exception {
        runner.onMain(() -> {
            View tile = ((ViewGroup) field(images, "thumbnails").get(images)).getChildAt(index);
            if (!tile.performClick()) throw new IllegalStateException("No preview action");
            AlertDialog dialog = (AlertDialog) field(images, "dialog").get(images);
            var remove = dialog.getButton(AlertDialog.BUTTON_POSITIVE);
            if (!dialog.isShowing() || !"Remove attachment".contentEquals(remove.getText()) || !remove.performClick()) {
                throw new IllegalStateException("Preview must allow removing the selected image");
            }
            return null;
        });
        runner.waitForIdleSync();
    }

    private void removeFromMenu(int index) throws Exception {
        if (!runner.onMain(() -> thumbnail(index).performLongClick())) {
            throw new IllegalStateException("Holding a thumbnail did not open its menu");
        }
        long deadline = SystemClock.elapsedRealtime() + 5_000;
        do {
            runner.waitForIdleSync();
            var root = runner.getUiAutomation().getRootInActiveWindow();
            if (root != null) {
                for (var node : root.findAccessibilityNodeInfosByText("Remove attachment")) {
                    var row = node;
                    while (row != null && !row.isClickable()) row = row.getParent();
                    if (row != null && row.performAction(android.view.accessibility.AccessibilityNodeInfo.ACTION_CLICK)) return;
                }
            }
            SystemClock.sleep(40);
        } while (SystemClock.elapsedRealtime() < deadline);
        throw new IllegalStateException("Missing image removal menu action");
    }

    /** A noisy transparent PNG forces the smaller encoding without exceeding the picker limit. */
    private void checkResizedImage() throws Exception {
        Bitmap bitmap = Bitmap.createBitmap(1280, 1280, Bitmap.Config.ARGB_8888);
        ByteArrayOutputStream original = new ByteArrayOutputStream();
        try {
            Random random = new Random(42);
            int[] row = new int[bitmap.getWidth()];
            for (int y = 0; y < bitmap.getHeight(); y++) {
                for (int x = 0; x < row.length; x++) row[x] = 0xfe000000 | (random.nextInt() & 0xffffff);
                bitmap.setPixels(row, 0, row.length, 0, y, row.length, 1);
            }
            if (!bitmap.compress(Bitmap.CompressFormat.PNG, 100, original)) throw new IOException("PNG failed");
        } finally {
            bitmap.recycle();
        }
        int max = 3 * 5 * 1024 * 1024 / 4;
        if (original.size() <= max || original.size() > 8 * 1024 * 1024) throw new IOException("Unexpected PNG size");
        Class<?> type = app.getClassLoader().loadClass("app.peerspec.phone.ChatImage");
        Method prepare = type.getDeclaredMethod("prepare", java.io.InputStream.class);
        prepare.setAccessible(true);
        Object image = prepare.invoke(null, new ByteArrayInputStream(original.toByteArray()));
        Method bytes = type.getDeclaredMethod("bytes");
        bytes.setAccessible(true);
        byte[] sent = (byte[]) bytes.invoke(image);
        Bitmap decoded = BitmapFactory.decodeByteArray(sent, 0, sent.length);
        if (decoded == null) throw new IOException("Truncated PNG");
        try {
            if (sent.length > max || !decoded.hasAlpha() || decoded.getWidth() >= 1280
                    || decoded.getWidth() != decoded.getHeight()) {
                throw new IOException("Resized image lost transparency, aspect ratio or size bound");
            }
        } finally {
            decoded.recycle();
        }
    }

    private void rejectedInput() throws Exception {
        Class<?> type = app.getClassLoader().loadClass("app.peerspec.phone.ChatImage");
        Method prepare = type.getDeclaredMethod("prepare", java.io.InputStream.class);
        prepare.setAccessible(true);
        for (byte[] bytes : new byte[][]{new byte[8], new byte[8 * 1024 * 1024 + 1]}) {
            try {
                prepare.invoke(null, new ByteArrayInputStream(bytes));
                throw new IllegalStateException("Invalid image accepted");
            } catch (InvocationTargetException rejected) {
                if (!(rejected.getCause() instanceof IOException)) throw rejected;
            }
        }
    }

    /** Use the exact bytes prepared for Send as the authenticated reply for one message. */
    private void previewMessage(byte[] bytes) throws Exception {
        BitmapFactory.Options bounds = new BitmapFactory.Options();
        bounds.inJustDecodeBounds = true;
        BitmapFactory.decodeByteArray(bytes, 0, bytes.length, bounds);
        StringBuilder hash = new StringBuilder();
        for (byte part : MessageDigest.getInstance("SHA-256").digest(bytes)) {
            hash.append(String.format(java.util.Locale.ROOT, "%02x", part & 255));
        }
        String revision = hash.toString();
        JSONObject message = new JSONObject().put("revision", revision).put("bytes", bytes.length)
                .put("name", "checkout.png");
        ClassLoader loader = app.getClassLoader();
        Class<?> type = loader.loadClass("app.peerspec.phone.MessageImagePreview");
        Class<?> source = loader.loadClass("app.peerspec.phone.ReaderImages$Source");
        AtomicInteger requests = new AtomicInteger();
        Object reply = Proxy.newProxyInstance(loader, new Class<?>[]{source}, (unused, method, args) -> {
            if (!"read".equals(method.getName()) || !"picture-1".equals(args[0]) || !revision.equals(args[1])
                    || !Integer.valueOf(0).equals(args[2])) throw new IOException("Unexpected attachment request");
            requests.incrementAndGet();
            return new JSONObject().put("revision", revision).put("byte_length", bytes.length)
                    .put("media_type", bounds.outMimeType).put("width", bounds.outWidth).put("height", bounds.outHeight)
                    .put("bytes", Base64.getEncoder().encodeToString(bytes)).put("offset", 0).put("next_offset", JSONObject.NULL);
        });
        var reader = field(app, "readerImages");
        var constructor = type.getDeclaredConstructor(Activity.class, reader.getType(), source, String.class);
        constructor.setAccessible(true);
        Method bind = type.getDeclaredMethod("bind", JSONObject.class, boolean.class);
        bind.setAccessible(true);
        View control = runner.onMain(() -> {
            View button = (View) constructor.newInstance(app, reader.get(app), reply, "picture-1");
            ((ViewGroup) field(app, "screen").get(app)).addView(button);
            bind.invoke(button, message, false);
            if (!button.isEnabled() || requests.get() != 0 || !button.performClick()) {
                throw new IllegalStateException("Message image must load on demand");
            }
            return button;
        });
        long deadline = SystemClock.elapsedRealtime() + 5_000;
        while (!runner.onMain(() -> {
            Dialog dialog = (Dialog) field(control, "dialog").get(control);
            ArrayList<View> views = new ArrayList<>();
            dialog.getWindow().getDecorView().findViewsWithText(views, "Message image", View.FIND_VIEWS_WITH_CONTENT_DESCRIPTION);
            return views.stream().anyMatch(view -> view instanceof ImageView image && image.getDrawable() != null
                    && image.getWidth() > 0 && image.getHeight() > 0);
        })) {
            if (SystemClock.elapsedRealtime() > deadline) throw new IllegalStateException("Message image did not load");
            SystemClock.sleep(40);
        }
        runner.onMain(() -> {
            Dialog dialog = (Dialog) field(control, "dialog").get(control);
            bind.invoke(control, message, true);
            if (dialog.isShowing() || control.isShown() || requests.get() != 1) {
                throw new IllegalStateException("A withdrawn image must close");
            }
            return null;
        });
    }

    private void checkAttachmentMenu(boolean screenshots) throws Exception {
        if (!runner.onMain(() -> NearbyRunner.namedView(app, "Add attachment", true).performClick())) {
            throw new IllegalStateException("Could not add to a draft with two pictures.");
        }
        long deadline = SystemClock.elapsedRealtime() + 5_000;
        do {
            runner.waitForIdleSync();
            var root = runner.getUiAutomation().getRootInActiveWindow();
            if (root != null && root.findAccessibilityNodeInfosByText("Paste image").isEmpty()
                    && List.of("Upload photo", "Upload file", "Camera").stream()
                    .allMatch(label -> !root.findAccessibilityNodeInfosByText(label).isEmpty())) {
                if (screenshots) saveScreenshot("attachment-menu.png");
                runner.sendKeyDownUpSync(android.view.KeyEvent.KEYCODE_BACK);
                runner.waitForIdleSync();
                return;
            }
            SystemClock.sleep(40);
        } while (SystemClock.elapsedRealtime() < deadline);
        throw new IllegalStateException("Missing attachment source.");
    }

    private void capture() throws Exception {
        runner.onMain(() -> {
            Object picker = field(app, "modelPicker").get(app);
            View model = (View) field(picker, "button").get(picker);
            if (!"Change model: GPT-5.4 · high".contentEquals(model.getContentDescription())) {
                throw new IllegalStateException("The selected model was not accessible.");
            }
            int minimum = Math.round(48 * app.getResources().getDisplayMetrics().density);
            for (View action : new View[]{model, (View) field(app, "sendButton").get(app),
                    (View) field(app, "messageModeButton").get(app), (View) field(images, "attach").get(images),
                    thumbnail(0), thumbnail(1),
                    (View) field(app, "microphoneButton").get(app)}) {
                android.graphics.Rect bounds = new android.graphics.Rect();
                if (!action.getGlobalVisibleRect(bounds) || bounds.width() != action.getWidth()
                        || bounds.height() != action.getHeight() || bounds.width() < minimum || bounds.height() < minimum) {
                    throw new IllegalStateException("A composer action was clipped or too small.");
                }
            }
            ((View) field(app, "screenScroll").get(app)).scrollTo(0, ((View) field(app, "screen").get(app)).getHeight());
            return null;
        });
        runner.waitForIdleSync();
        saveScreenshot("chat-image.png");
    }

    private void saveScreenshot(String name) throws IOException {
        Bitmap screenshot = runner.getUiAutomation().takeScreenshot();
        try (var out = new FileOutputStream(new File(app.getExternalCacheDir(), name))) {
            if (!screenshot.compress(Bitmap.CompressFormat.PNG, 100, out)) throw new IOException("Screenshot failed");
        } finally { screenshot.recycle(); }
    }
}
