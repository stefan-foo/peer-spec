package app.peerspec.phone.fixture;

import android.app.Activity;
import android.app.Instrumentation;
import android.graphics.Bitmap;
import android.graphics.Color;
import android.graphics.Rect;
import android.graphics.drawable.BitmapDrawable;
import android.os.CancellationSignal;
import android.os.Handler;
import android.os.Looper;
import android.os.SystemClock;
import android.text.Spanned;
import android.text.style.ImageSpan;
import android.text.style.URLSpan;
import android.view.PixelCopy;
import android.view.View;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.TextView;

import org.json.JSONObject;

import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.lang.reflect.Constructor;
import java.lang.reflect.Field;
import java.lang.reflect.Method;
import java.lang.reflect.Proxy;
import java.net.Socket;
import java.security.MessageDigest;
import java.util.Base64;
import java.util.List;
import java.util.Objects;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.ScheduledFuture;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicInteger;
import java.util.concurrent.atomic.AtomicReference;
import java.util.function.Consumer;

/** Emulator exercise of the native reader after the authenticated response boundary. */
final class ReaderPreviewFixture {
    private static final String SPEC = "fixture-spec";
    private static final String PATH = "images/fixture.png";
    private final Instrumentation instrumentation;
    private final Activity app;
    private final Class<?> imagesType;
    private final Class<?> sourceType;
    private final Class<?> jobType;
    private final Class<?> markupType;
    private final Method show;
    private final Method foreground;
    private final Method close;
    private final Method prepare;
    private final Method bind;
    private final Method renderDocument;
    private final Method clearScreen;
    private final Constructor<?> jobConstructor;
    private final Constructor<?> imagesConstructor;
    private final Sample sample;
    private Object images;

    private record Sample(byte[] bytes, String revision) {}
    private interface Checked { void run() throws Exception; }

    ReaderPreviewFixture(Instrumentation instrumentation, Activity app) throws Exception {
        this.instrumentation = instrumentation;
        this.app = app;
        ClassLoader loader = app.getClassLoader();
        imagesType = loader.loadClass("app.peerspec.phone.ReaderImages");
        sourceType = loader.loadClass("app.peerspec.phone.ReaderImages$Source");
        jobType = loader.loadClass("app.peerspec.phone.ReaderImages$Job");
        markupType = loader.loadClass("app.peerspec.phone.ReaderImageMarkup");
        Class<?> documentType = loader.loadClass("app.peerspec.phone.ReaderImageMarkup$Document");
        Class<?> inlineType = loader.loadClass("app.peerspec.phone.InlineImagePreview");
        show = accessible(imagesType.getDeclaredMethod("show", sourceType, List.class, int.class));
        foreground = accessible(imagesType.getDeclaredMethod("foreground", boolean.class));
        close = accessible(imagesType.getDeclaredMethod("close"));
        prepare = accessible(markupType.getDeclaredMethod("prepare", String.class, String.class));
        bind = accessible(inlineType.getDeclaredMethod("bind", TextView.class, CharSequence.class,
                documentType, int.class, int.class));
        renderDocument = accessible(app.getClass().getDeclaredMethod("renderDocument", JSONObject.class));
        clearScreen = accessible(app.getClass().getDeclaredMethod("clearScreen"));
        jobConstructor = jobType.getDeclaredConstructor(String.class, String.class, int.class, int.class,
                Consumer.class, Consumer.class);
        jobConstructor.setAccessible(true);
        imagesConstructor = imagesType.getDeclaredConstructor(Handler.class);
        imagesConstructor.setAccessible(true);
        sample = makeSample();
    }

    void run(boolean screenshots) throws Exception {
        onMain(() -> {
            clearScreen.invoke(app);
            images = imagesConstructor.newInstance(new Handler(Looper.getMainLooper()));
            foreground.invoke(images, true);
        });
        try {
            longFilename();
            standaloneImage();
            inlineThumbnail();
            rejectedMarkup();
            staleRevision();
            navigationCancelsRead(false);
            navigationCancelsRead(true);
            boolean returnedToSource = linkedDocumentHistory();
            markdownTableAndLinks(screenshots);
            if (!returnedToSource) throw new IllegalStateException("Back lost the source document after switching tabs.");
            literalSource();
            passiveHtmlBoundary();
            passiveHtmlRendering();
        } catch (Exception failure) {
            // Report only fixture-owned assertions to the runner. App errors may carry user data.
            var origin = failure.getStackTrace();
            if (failure instanceof IllegalStateException && origin.length != 0
                    && origin[0].getClassName().equals(getClass().getName())) {
                android.os.Bundle result = new android.os.Bundle();
                result.putString("reader_assertion", failure.getMessage());
                instrumentation.sendStatus(0, result);
            }
            throw failure;
        } finally {
            onMain(() -> {
                close.invoke(images);
                clearScreen.invoke(app);
            });
        }
    }

    private void longFilename() throws Exception {
        String name = "architecture-review-with-a-long-common-prefix-for-the-android-layout-v2.html";
        String path = "evidence/screens/" + name;
        ClassLoader loader = app.getClassLoader();
        Class<?> file = loader.loadClass("app.peerspec.phone.SpecificationFileTree$File");
        Class<?> tree = loader.loadClass("app.peerspec.phone.SpecificationFileTree");
        Class<?> choices = loader.loadClass("app.peerspec.phone.MainActivity$FolderChoices");
        var leaf = file.getDeclaredConstructor(String.class, String.class, boolean.class);
        var inventory = tree.getDeclaredConstructor(List.class);
        var folders = choices.getDeclaredConstructor(String.class, String.class, java.util.Set.class);
        leaf.setAccessible(true);
        inventory.setAccessible(true);
        folders.setAccessible(true);
        var source = inventory.newInstance(List.of(leaf.newInstance(path, name, true)));
        var expanded = folders.newInstance("ab".repeat(32), SPEC, java.util.Set.of("evidence", "evidence/screens"));
        Method render = accessible(app.getClass().getDeclaredMethod("addFileTreeRows",
                LinearLayout.class, tree, String.class, choices));
        onMain(() -> {
            LinearLayout rows = new LinearLayout(app);
            rows.setOrientation(LinearLayout.VERTICAL);
            render.invoke(app, rows, source, "evidence/screens", expanded);
            int width = Math.round(320 * app.getResources().getDisplayMetrics().density);
            rows.measure(View.MeasureSpec.makeMeasureSpec(width, View.MeasureSpec.EXACTLY),
                    View.MeasureSpec.makeMeasureSpec(0, View.MeasureSpec.UNSPECIFIED));
            rows.layout(0, 0, width, rows.getMeasuredHeight());
            LinearLayout row = (LinearLayout) rows.getChildAt(0);
            TextView caption = (TextView) row.getChildAt(1);
            var layout = caption.getLayout();
            int hidden = layout.getEllipsisCount(0);
            int end = layout.getEllipsisStart(0) + hidden;
            if (hidden == 0 || end > name.length() - "v2.html".length()
                    || !path.contentEquals(row.getTooltipText()) || !path.contentEquals(row.getContentDescription())) {
                throw new IllegalStateException("A narrow file row lost its distinguishing suffix or full path.");
            }
        });
    }

    private void standaloneImage() throws Exception {
        AtomicReference<ImageView> view = new AtomicReference<>();
        CountDownLatch complete = new CountDownLatch(1);
        AtomicReference<Exception> failure = new AtomicReference<>();
        onMain(() -> {
            ImageView image = new ImageView(app);
            image.setContentDescription("Fixture image");
            image.setScaleType(ImageView.ScaleType.FIT_CENTER);
            int height = (int) (200 * app.getResources().getDisplayMetrics().density);
            ((LinearLayout) field(app, "screen").get(app)).addView(image,
                    new LinearLayout.LayoutParams(-1, height));
            view.set(image);
            Object job = job(PATH, null, bitmap -> {
                image.setImageBitmap(bitmap);
                complete.countDown();
            }, error -> {
                failure.set(error);
                complete.countDown();
            });
            show.invoke(images, source(new AtomicInteger(), null), List.of(job), 2_097_152);
        });
        await(complete, "Standalone image did not finish");
        instrumentation.waitForIdleSync();
        onMain(() -> {
            if (failure.get() != null || !(view.get().getDrawable() instanceof BitmapDrawable bitmap)
                    || bitmap.getBitmap().getWidth() != 2 || bitmap.getBitmap().getHeight() != 2
                    || view.get().getWidth() <= 0 || view.get().getHeight() <= 0) {
                throw new IllegalStateException("A valid standalone image did not decode into its view.");
            }
        });
    }

    private void inlineThumbnail() throws Exception {
        AtomicReference<ImageSpan> span = new AtomicReference<>();
        onMain(() -> {
            TextView text = new TextView(app);
            text.setTextColor(0xffe4e4e4);
            ((LinearLayout) field(app, "screen").get(app)).addView(text);
            Object doc = prepare.invoke(null, assetTag(sample.revision(), "Inline"), SPEC);
            List<?> jobs = bind(text, doc);
            if (jobs.size() != 1 || !text.getText().toString().contains("Inline")) {
                throw new IllegalStateException("The local image did not become an inline region.");
            }
            span.set(singleSpan(text));
            Object preview = span.get().getDrawable();
            if (((android.graphics.Paint) field(preview, "paint").get(preview)).getColor() != text.getCurrentTextColor()) {
                throw new IllegalStateException("Inline image fallback text ignored the reader appearance.");
            }
            show.invoke(images, source(new AtomicInteger(), sample.revision()), jobs, 262_144);
        });
        awaitSpanState(span.get(), "image", "Valid inline thumbnail did not appear.");
    }

    private void rejectedMarkup() throws Exception {
        onMain(() -> {
            TextView text = new TextView(app);
            String html = "<p><img src=\"https://example.invalid/tracker.png\" alt=\"Remote\"> "
                    + "<img alt=\"External\"> "
                    + assetTag(sample.revision(), "Wrong spec").replace(SPEC, "another-spec") + "</p>";
            Object doc = prepare.invoke(null, html, SPEC);
            List<?> jobs = bind(text, doc);
            String visible = text.getText().toString();
            if (!jobs.isEmpty() || !visible.trim().startsWith("Image unavailable")
                    || !visible.contains("External (image unavailable)")
                    || !visible.contains("Wrong spec (image unavailable)")
                    || ((Spanned) text.getText()).getSpans(0, text.length(), ImageSpan.class).length != 0) {
                throw new IllegalStateException("External or foreign images were not inert fallbacks.");
            }
        });
    }

    private void staleRevision() throws Exception {
        AtomicReference<ImageSpan> span = new AtomicReference<>();
        AtomicInteger reads = new AtomicInteger();
        String stale = "0".repeat(64);
        onMain(() -> {
            TextView text = new TextView(app);
            ((LinearLayout) field(app, "screen").get(app)).addView(text);
            Object doc = prepare.invoke(null, assetTag(stale, "Stale"), SPEC);
            List<?> jobs = bind(text, doc);
            if (jobs.size() != 1) throw new IllegalStateException("Stale fixture tag was not recognized.");
            span.set(singleSpan(text));
            show.invoke(images, source(reads, stale), jobs, 262_144);
        });
        awaitSpanState(span.get(), "unavailable", "Stale revision did not fall back.");
        onMain(() -> {
            if (reads.get() != 1 || !"Stale (preview unavailable)".contentEquals(
                    span.get().getContentDescription())) {
                throw new IllegalStateException("Stale image was displayed or retried.");
            }
        });
    }

    private void literalSource() throws Exception {
        onMain(() -> {
            String raw = "<img src=\"https://example.invalid/tracker.png\"><script>alert(1)</script>";
            field(app, "currentSpecification").set(app, SPEC);
            renderDocument.invoke(app, new JSONObject().put("revision", sample.revision()).put("source", raw));
            TextView text = (TextView) field(app, "documentView").get(app);
            if (text == null || !raw.contentEquals(text.getText())
                    || text.getText() instanceof Spanned spans
                            && (spans.getSpans(0, text.length(), ImageSpan.class).length != 0
                                    || spans.getSpans(0, text.length(), URLSpan.class).length != 0)) {
                throw new IllegalStateException("Raw HTML was interpreted instead of shown literally.");
            }
        });
    }

    private boolean linkedDocumentHistory() throws Exception {
        AtomicReference<Boolean> returned = new AtomicReference<>(false);
        var worker = (java.util.concurrent.ThreadPoolExecutor) field(app, "network").get(app);
        CountDownLatch release = new CountDownLatch(1);
        worker.submit(() -> { release.await(); return null; });
        try {
            onMain(() -> {
                Field saved = field(app, "saved");
                Object original = saved.get(app);
                var endpoint = saved.getType().getDeclaredConstructor(String.class, int.class, String.class);
                endpoint.setAccessible(true);
                try {
                    saved.set(app, endpoint.newInstance("192.168.56.1", 37841, "ab".repeat(32)));
                    Class<?> origin = field(app, "readerOrigin").getType();
                    Field specification = origin.getField("SPECIFICATION");
                    specification.setAccessible(true);
                    accessible(app.getClass().getDeclaredMethod("showDocument", String.class, String.class,
                            String.class, origin)).invoke(app, SPEC, "requirements.md", "Requirements",
                                    specification.get(null));
                    Class<?> link = app.getClassLoader().loadClass("app.peerspec.phone.ReaderLink");
                    var target = link.getDeclaredConstructor(String.class, String.class, String.class);
                    target.setAccessible(true);
                    accessible(app.getClass().getDeclaredMethod("followReaderLink", link))
                            .invoke(app, target.newInstance("tasks.md", "", null));
                    accessible(app.getClass().getDeclaredMethod("selectDiscussions")).invoke(app);
                    accessible(app.getClass().getDeclaredMethod("selectSpecifications")).invoke(app);
                    ((View) field(app, "toolbarBack").get(app)).performClick();
                    returned.set("requirements.md".equals(field(app, "currentDocument").get(app)));
                } finally {
                    clearScreen.invoke(app);
                    saved.set(app, original);
                }
            });
        } finally {
            worker.getQueue().clear();
            release.countDown();
        }
        return returned.get();
    }

    private void markdownTableAndLinks(boolean screenshots) throws Exception {
        String table = "<table><thead><tr><th>Document</th><th>Destination</th><th>Review notes</th></tr></thead>"
                + "<tbody><tr><td><a data-ps-doc=\"tasks.md\">Tasks</a></td>"
                + "<td><a data-ps-external=\"https://example.org/review\">Project website</a></td>"
                + "<td><a href=\"file:///private\">Ready for review</a></td></tr></tbody></table>";
        AtomicReference<TextView> externalCell = new AtomicReference<>();
        AtomicReference<View> documentMenu = new AtomicReference<>();
        onMain(() -> {
            field(app, "currentSpecification").set(app, SPEC);
            field(app, "currentDocument").set(app, "requirements.md");
            Field page = field(app, "page");
            for (Object destination : page.getType().getEnumConstants()) {
                if (((Enum<?>) destination).name().equals("DOCUMENT")) page.set(app, destination);
            }
            accessible(app.getClass().getDeclaredMethod("configureDocumentToolbar", String.class, String.class,
                    String.class, String.class, boolean.class)).invoke(app, SPEC, "requirements.md",
                            "Requirements", "Review plan", true);
            ((View) field(app, "workbenchTabs").get(app)).setVisibility(View.VISIBLE);
            renderDocument.invoke(app, new JSONObject().put("revision", "markdown-fixture").put("html",
                    "<h1 id=\"h-0\">Review plan<span id=\"md-overview\"></span></h1>"
                    + "<p>Review the specification documents before closing the discussion.</p>" + table
                    + "<p><a href=\"#md-review\">Review checklist</a></p>"
                    + "<p>Read the proposal with the team.</p>".repeat(40)
                    + "<h2>Review checklist<span id=\"md-review\"></span></h2>"));
        });
        instrumentation.waitForIdleSync();
        onMain(() -> {
            LinearLayout reader = (LinearLayout) field(app, "markdownReader").get(app);
            LinearLayout actions = (LinearLayout) field(app, "toolbarActions").get(app);
            Rect documentBounds = new Rect(), controlBounds = new Rect();
            ((View) field(app, "screenScroll").get(app)).getGlobalVisibleRect(documentBounds);
            boolean hasOutline = false, hasDiscuss = false;
            for (int i = 0; i < actions.getChildCount(); i++) {
                View action = actions.getChildAt(i);
                if (!action.getGlobalVisibleRect(controlBounds) || Rect.intersects(controlBounds, documentBounds)) {
                    throw new IllegalStateException("A reader action covers document content.");
                }
                String label = String.valueOf(action.getContentDescription());
                if (label.equals("Document actions")) documentMenu.set(action);
                if (label.equals("Outline")) hasOutline = true;
                if (label.equals("Discuss this document")) hasDiscuss = true;
            }
            if (documentMenu.get() == null && !(hasOutline && hasDiscuss)) {
                throw new IllegalStateException("Missing accessible reader toolbar actions.");
            }
            LinearLayout tabs = (LinearLayout) field(app, "workbenchTabs").get(app);
            int visibleTabs = 0;
            for (int i = 0; i < tabs.getChildCount(); i++) {
                View tab = tabs.getChildAt(i);
                if (tab.getVisibility() == View.GONE) continue;
                visibleTabs++;
                int target = Math.round(48 * app.getResources().getDisplayMetrics().density);
                if (!(tab instanceof android.widget.ImageButton icon) || icon.getDrawable() == null
                        || tab.getContentDescription() == null || !tab.getContentDescription().equals(tab.getTooltipText())
                        || tab.getHeight() < target || tab.getWidth() < target || !tab.isFocusable()) {
                    throw new IllegalStateException("A navigation icon lost its label, focus or touch target.");
                }
            }
            if (visibleTabs != 2) throw new IllegalStateException("Expected two single-PC destinations.");
            android.widget.HorizontalScrollView scroll = (android.widget.HorizontalScrollView) reader.getChildAt(1);
            android.widget.TableLayout grid = (android.widget.TableLayout) scroll.getChildAt(0);
            android.widget.TableRow headers = (android.widget.TableRow) grid.getChildAt(0);
            android.widget.TableRow values = (android.widget.TableRow) grid.getChildAt(2);
            for (int i = 0; i < 3; i++) {
                TextView header = (TextView) headers.getChildAt(i), value = (TextView) values.getChildAt(i);
                var info = value.createAccessibilityNodeInfo().getCollectionItemInfo();
                if (header.getWidth() == 0 || header.getLeft() != value.getLeft() || !header.isAccessibilityHeading()
                        || info == null || info.getRowIndex() != 1 || info.getColumnIndex() != i
                        || !value.isTextSelectable()) throw new IllegalStateException("Lost native table geometry or semantics.");
                Spanned content = (Spanned) value.getText();
                var links = content.getSpans(0, content.length(), android.text.style.ClickableSpan.class);
                if (links.length != (i < 2 ? 1 : 0) || (links.length > 0 && links[0] instanceof URLSpan)) {
                    throw new IllegalStateException("Table links escaped the reader reference checks.");
                }
                if (i == 1) externalCell.set(value);
            }
        });
        if (screenshots) {
            Bitmap image = instrumentation.getUiAutomation().takeScreenshot();
            try (var file = new java.io.FileOutputStream(new java.io.File(app.getExternalCacheDir(), "markdown-reader.png"))) {
                if (!image.compress(Bitmap.CompressFormat.PNG, 100, file)) throw new IOException("Cannot save reader screenshot.");
            } finally { image.recycle(); }
        }
        if (documentMenu.get() != null) {
            onMain(() -> documentMenu.get().performClick());
            requireDialogActions("Outline", "Discuss this document");
        }
        onMain(() -> {
            TextView cell = externalCell.get();
            Spanned text = (Spanned) cell.getText();
            text.getSpans(0, text.length(), android.text.style.ClickableSpan.class)[0].onClick(cell);
        });
        requireDialogActions("https://example.org/review", "Copy link");
        onMain(() -> {
            LinearLayout reader = (LinearLayout) field(app, "markdownReader").get(app);
            TextView after = (TextView) reader.getChildAt(2);
            Spanned content = (Spanned) after.getText();
            var back = content.getSpans(0, content.length(), android.text.style.ClickableSpan.class);
            if (back.length != 1) throw new IllegalStateException("Missing heading link after the table.");
            back[0].onClick(after);
            View scroll = (View) field(app, "screenScroll").get(app);
            if (scroll.canScrollVertically(1) || scroll.getScrollY() == 0) {
                throw new IllegalStateException("The link selected earlier prose instead of the final heading.");
            }
        });
    }

    private void requireDialogActions(String first, String second) throws Exception {
        long deadline = SystemClock.uptimeMillis() + 5_000;
        while (SystemClock.uptimeMillis() < deadline) {
            var root = instrumentation.getUiAutomation().getRootInActiveWindow();
            if (root != null && !root.findAccessibilityNodeInfosByText(first).isEmpty()
                    && !root.findAccessibilityNodeInfosByText(second).isEmpty()) {
                instrumentation.sendKeyDownUpSync(android.view.KeyEvent.KEYCODE_BACK);
                instrumentation.waitForIdleSync();
                return;
            }
            SystemClock.sleep(50);
        }
        throw new IllegalStateException("Missing expected reader actions: " + first + ", " + second);
    }

    private void passiveHtmlBoundary() throws Exception {
        ClassLoader loader = app.getClassLoader();
        Method open = accessible(loader.loadClass("app.peerspec.phone.HtmlDesignPreview")
                .getDeclaredMethod("open", Activity.class, String.class, String.class));
        onMain(() -> {
            android.app.Dialog dialog = (android.app.Dialog) open.invoke(null, app, "Design", "<p>Reading</p>");
            try {
                android.webkit.WebView browser = findBrowser(dialog.getWindow().getDecorView());
                android.webkit.WebSettings settings = browser.getSettings();
                if (settings.getJavaScriptEnabled() || settings.getAllowFileAccess() || settings.getAllowContentAccess()
                        || settings.getDomStorageEnabled() || !settings.getBlockNetworkLoads()) {
                    throw new IllegalStateException("Active or external content is enabled in the preview.");
                }
                var client = browser.getWebViewClient();
                for (String url : List.of("https://example.invalid/font", "file:///android_asset/test",
                        "content://example.invalid/file", "https://preview.invalid/design")) {
                    var request = resourceRequest(url, false);
                    if (client.shouldInterceptRequest(browser, request).getStatusCode() != 403
                            || !client.shouldOverrideUrlLoading(browser, request)) {
                        throw new IllegalStateException("Preview accepted a resource or navigation.");
                    }
                }
                var main = client.shouldInterceptRequest(browser, resourceRequest("https://preview.invalid/design", true));
                if (main.getStatusCode() != 200 || !main.getResponseHeaders().get("Content-Security-Policy")
                        .contains("sandbox; default-src 'none'")) {
                    throw new IllegalStateException("The preview document lost its sandbox policy.");
                }
            } finally {
                dialog.dismiss();
            }
        });
    }

    private void passiveHtmlRendering() throws Exception {
        ClassLoader loader = app.getClassLoader();
        Method open = accessible(loader.loadClass("app.peerspec.phone.HtmlDesignPreview")
                .getDeclaredMethod("open", Activity.class, String.class, String.class));
        String css = "<style>@import url('data:text/css,body%7Bbackground-color%3Ared!important%7D');"
                + "body{background-color:#128040}</style><main>Reading</main>";
        Method preview = accessible(loader.loadClass("app.peerspec.phone.HtmlDesign")
                .getDeclaredMethod("preview", String.class));
        String sanitized = (String) preview.invoke(null, css);
        if (!sanitized.contains("data:text/css")) {
            throw new IllegalStateException("The CSS import was removed before reaching WebView.");
        }
        AtomicReference<android.app.Dialog> dialog = new AtomicReference<>();
        AtomicReference<android.webkit.WebView> browser = new AtomicReference<>();
        onMain(() -> {
            dialog.set((android.app.Dialog) open.invoke(null, app, "Design", sanitized));
            browser.set(findBrowser(dialog.get().getWindow().getDecorView()));
        });
        try {
            long until = SystemClock.uptimeMillis() + 5_000;
            boolean loaded = false;
            while (SystemClock.uptimeMillis() < until) {
                AtomicReference<Boolean> ready = new AtomicReference<>(false);
                onMain(() -> ready.set("https://preview.invalid/design".equals(browser.get().getUrl())
                        && browser.get().getProgress() == 100));
                if (ready.get()) {
                    loaded = true;
                    break;
                }
                SystemClock.sleep(25);
            }
            if (!loaded) throw new IllegalStateException("The passive design did not finish loading.");
            CountDownLatch frame = new CountDownLatch(1);
            onMain(() -> browser.get().postVisualStateCallback(1, new android.webkit.WebView.VisualStateCallback() {
                @Override public void onComplete(long requestId) { frame.countDown(); }
            }));
            await(frame, "The passive design did not render.");
            Bitmap pixel = Bitmap.createBitmap(1, 1, Bitmap.Config.ARGB_8888);
            try {
                CountDownLatch copied = new CountDownLatch(1);
                AtomicInteger result = new AtomicInteger(-1);
                onMain(() -> {
                    Rect available = new Rect(), visible = new Rect();
                    app.getWindow().getDecorView().getWindowVisibleDisplayFrame(available);
                    if (!browser.get().getGlobalVisibleRect(visible) || visible.height() < available.height() * 0.75f) {
                        throw new IllegalStateException("The short design occupies only " + visible.height()
                                + " pixels of the available " + available.height() + " pixels.");
                    }
                    int[] location = new int[2];
                    browser.get().getLocationInWindow(location);
                    Rect center = new Rect(location[0] + browser.get().getWidth() / 2,
                            location[1] + browser.get().getHeight() / 2,
                            location[0] + browser.get().getWidth() / 2 + 1,
                            location[1] + browser.get().getHeight() / 2 + 1);
                    PixelCopy.request(dialog.get().getWindow(), center, pixel,
                            code -> { result.set(code); copied.countDown(); },
                            new Handler(Looper.getMainLooper()));
                });
                await(copied, "The passive design frame could not be read.");
                int color = pixel.getPixel(0, 0);
                if (result.get() != PixelCopy.SUCCESS || Math.abs(Color.red(color) - 18) > 8
                        || Math.abs(Color.green(color) - 128) > 8 || Math.abs(Color.blue(color) - 64) > 8) {
                    throw new IllegalStateException("The CSS import changed the passive design, or its frame was unavailable."
                            + " PixelCopy result=" + result.get() + ", color=" + color);
                }
            } finally {
                pixel.recycle();
            }
        } finally {
            onMain(() -> dialog.get().dismiss());
        }
    }

    private static android.webkit.WebResourceRequest resourceRequest(String url, boolean mainFrame) {
        return new android.webkit.WebResourceRequest() {
            public android.net.Uri getUrl() { return android.net.Uri.parse(url); }
            public boolean isForMainFrame() { return mainFrame; }
            public boolean isRedirect() { return false; }
            public boolean hasGesture() { return false; }
            public String getMethod() { return "GET"; }
            public java.util.Map<String, String> getRequestHeaders() { return java.util.Collections.emptyMap(); }
        };
    }

    private static android.webkit.WebView findBrowser(android.view.View view) {
        if (view instanceof android.webkit.WebView browser) return browser;
        if (view instanceof android.view.ViewGroup group) {
            for (int i = 0; i < group.getChildCount(); i++) {
                var child = findBrowser(group.getChildAt(i));
                if (child != null) return child;
            }
        }
        return null;
    }

    private void navigationCancelsRead(boolean beforeAttachment) throws Exception {
        Method watchSocket = accessible(app.getClassLoader().loadClass("app.peerspec.phone.PhoneClient")
                .getDeclaredMethod("watchSocket", Socket.class, CancellationSignal.class, int.class));
        CountDownLatch reading = new CountDownLatch(1), closed = new CountDownLatch(1), rendered = new CountDownLatch(1);
        CountDownLatch attach = new CountDownLatch(beforeAttachment ? 1 : 0);
        AtomicInteger staleCallbacks = new AtomicInteger();
        // Exercise the actual per-socket close registration without a listening port.
        try (Socket pending = new Socket() {
                 @Override public void close() throws IOException { super.close(); closed.countDown(); }
             }; Socket unrelated = new Socket()) {
            ScheduledFuture<?> unrelatedDeadline = (ScheduledFuture<?>) watchSocket.invoke(null, unrelated, null, 30);
            try {
                Object blocked = Proxy.newProxyInstance(app.getClassLoader(), new Class<?>[]{sourceType}, (p, m, args) -> {
                    CancellationSignal read = (CancellationSignal) args[3];
                    if (beforeAttachment) reading.countDown();
                    await(attach, "The replacement page did not open.");
                    ScheduledFuture<?> deadline = (ScheduledFuture<?>) watchSocket.invoke(null, pending, read, 30);
                    try {
                        reading.countDown();
                        await(closed, "The abandoned image socket stayed open.");
                        throw new IOException("Read cancelled");
                    } finally {
                        read.setOnCancelListener(null);
                        deadline.cancel(false);
                    }
                });
                onMain(() -> show.invoke(images, blocked, List.of(job(PATH, null,
                        bitmap -> staleCallbacks.incrementAndGet(), error -> staleCallbacks.incrementAndGet())), 262_144));
                await(reading, "The first image read did not start.");
                onMain(() -> show.invoke(images, source(new AtomicInteger(), null), List.of(job(PATH, null,
                        bitmap -> rendered.countDown(), error -> {})), 262_144));
                attach.countDown();
                await(rendered, "The replacement page waited for the abandoned image.");
                if (!pending.isClosed() || unrelated.isClosed() || staleCallbacks.get() != 0) {
                    throw new IllegalStateException("Image cancellation escaped its request or updated the wrong page.");
                }
            } finally {
                attach.countDown();
                unrelatedDeadline.cancel(false);
            }
        }
    }

    private Object source(AtomicInteger reads, String expectedPin) {
        return Proxy.newProxyInstance(app.getClassLoader(), new Class<?>[]{sourceType}, (proxy, method, args) -> {
            if (!"read".equals(method.getName())) throw new IllegalStateException(method.getName());
            reads.incrementAndGet();
            if (!PATH.equals(args[0]) || !Objects.equals(expectedPin, args[1])
                    || ((Integer) args[2]) != 0) {
                throw new IllegalStateException("Unexpected local image request.");
            }
            // This is the post-authentication response boundary. The fixture does not impersonate a PC.
            return new JSONObject().put("revision", sample.revision()).put("media_type", "image/png")
                    .put("width", 2).put("height", 2).put("byte_length", sample.bytes().length)
                    .put("offset", 0).put("bytes", Base64.getEncoder().encodeToString(sample.bytes()))
                    .put("next_offset", JSONObject.NULL);
        });
    }

    private Object job(String path, String revision, Consumer<Bitmap> display,
                       Consumer<Exception> unavailable) throws Exception {
        return jobConstructor.newInstance(path, revision, 96, 96, display, unavailable);
    }

    private List<?> bind(TextView text, Object doc) throws Exception {
        Method html = accessible(doc.getClass().getDeclaredMethod("html"));
        CharSequence rendered = android.text.Html.fromHtml((String) html.invoke(doc), android.text.Html.FROM_HTML_MODE_COMPACT);
        return (List<?>) bind.invoke(null, text, rendered, doc, 96, 96);
    }

    private ImageSpan singleSpan(TextView text) {
        Spanned content = (Spanned) text.getText();
        ImageSpan[] spans = content.getSpans(0, content.length(), ImageSpan.class);
        if (spans.length != 1) throw new IllegalStateException("Expected one native inline image span.");
        return spans[0];
    }

    private void awaitSpanState(ImageSpan span, String name, String message) throws Exception {
        Field state = field(span.getDrawable(), name);
        long until = SystemClock.uptimeMillis() + 5_000;
        while (SystemClock.uptimeMillis() < until) {
            AtomicReference<Object> value = new AtomicReference<>();
            onMain(() -> value.set(state.get(span.getDrawable())));
            if (name.equals("image") ? value.get() != null : Boolean.TRUE.equals(value.get())) return;
            SystemClock.sleep(25);
        }
        throw new IllegalStateException(message);
    }

    private void onMain(Checked action) throws Exception {
        AtomicReference<Exception> failure = new AtomicReference<>();
        instrumentation.runOnMainSync(() -> {
            try { action.run(); }
            catch (Exception error) { failure.set(error); }
        });
        if (failure.get() != null) throw failure.get();
    }

    private static void await(CountDownLatch latch, String message) throws Exception {
        if (!latch.await(5, TimeUnit.SECONDS)) throw new IllegalStateException(message);
    }

    private static Field field(Object target, String name) throws Exception {
        Field result = target.getClass().getDeclaredField(name);
        result.setAccessible(true);
        return result;
    }

    private static Method accessible(Method method) {
        method.setAccessible(true);
        return method;
    }

    private static String assetTag(String revision, String alt) {
        return "<img data-ps-asset=\"" + PATH + "\" data-ps-asset-spec=\"" + SPEC
                + "\" data-ps-asset-revision=\"" + revision + "\" alt=\"" + alt + "\">";
    }

    private static Sample makeSample() throws Exception {
        Bitmap bitmap = Bitmap.createBitmap(2, 2, Bitmap.Config.ARGB_8888);
        bitmap.eraseColor(Color.BLUE);
        ByteArrayOutputStream output = new ByteArrayOutputStream();
        if (!bitmap.compress(Bitmap.CompressFormat.PNG, 100, output)) {
            throw new IllegalStateException("Could not create local PNG fixture.");
        }
        bitmap.recycle();
        byte[] bytes = output.toByteArray();
        byte[] digest = MessageDigest.getInstance("SHA-256").digest(bytes);
        char[] hex = "0123456789abcdef".toCharArray();
        StringBuilder revision = new StringBuilder(64);
        for (byte value : digest) {
            revision.append(hex[(value >>> 4) & 15]).append(hex[value & 15]);
        }
        return new Sample(bytes, revision.toString());
    }
}
