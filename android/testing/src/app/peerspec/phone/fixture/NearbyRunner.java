package app.peerspec.phone.fixture;

import android.app.Activity;
import android.app.Instrumentation;
import android.widget.LinearLayout;
import android.widget.ProgressBar;
import android.content.Context;
import android.content.Intent;
import android.content.SharedPreferences;
import android.graphics.Rect;
import android.net.ConnectivityManager;
import android.net.LinkProperties;
import android.net.Network;
import android.net.NetworkCapabilities;
import android.net.nsd.NsdManager;
import android.net.nsd.NsdServiceInfo;
import android.os.Build;
import android.os.Bundle;
import android.os.SystemClock;
import android.util.Log;
import android.view.View;
import android.view.ViewGroup;
import android.view.WindowInsets;
import android.widget.EditText;
import android.widget.RadioButton;
import android.widget.ScrollView;
import android.widget.TextView;

import org.json.JSONObject;
import org.json.JSONArray;

import java.lang.reflect.Constructor;
import java.lang.reflect.Field;
import java.lang.reflect.Method;
import java.net.Inet4Address;
import java.net.InetAddress;
import java.security.KeyStore;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.concurrent.Callable;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Future;
import java.util.concurrent.FutureTask;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicBoolean;
import java.util.concurrent.atomic.AtomicInteger;
import java.util.concurrent.atomic.AtomicReference;
import java.util.function.Consumer;

/** An emulator-only NSD observation and entry into the ordinary production comparison UI. */
public final class NearbyRunner extends Instrumentation {
    private static final String TAG = "PeerSpecNearbyE2E";
    private static final String ROW = "PeerSpec discovery fixture";
    private Bundle args;

    @Override public void onCreate(Bundle arguments) {
        super.onCreate(arguments);
        args = arguments;
        start();
    }

    @Override public void onStart() {
        Bundle result = new Bundle();
        try {
            if (!"ranchu".equals(Build.HARDWARE) && !"goldfish".equals(Build.HARDWARE)) {
                throw new IllegalStateException("Use an Android Studio emulator.");
            }
            Context context = getTargetContext();
            String mode = args.getString("mode", "pair");
            if ("photo-capture".equals(mode)) {
                new PhotoCaptureFixture(this).run();
                finish(Activity.RESULT_OK, result);
                return;
            }
            if ("seed-recovery".equals(mode)) {
                seedRecovery(context);
                finish(Activity.RESULT_OK, result);
                return;
            }
            if ("assert-recovered".equals(mode)) {
                assertRecovered(context);
                finish(Activity.RESULT_OK, result);
                return;
            }
            if ("identity-reset".equals(mode)) {
                assertIdentityReset(context);
                finish(Activity.RESULT_OK, result);
                return;
            }
            if ("navigation-queue".equals(mode)) {
                if (!context.getSharedPreferences("phone_connection", Context.MODE_PRIVATE)
                        .edit().clear().commit()) {
                    throw new IllegalStateException("Could not clear the fixture connection.");
                }
                Intent launch = new Intent().setClassName(context, "app.peerspec.phone.MainActivity")
                        .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK | Intent.FLAG_ACTIVITY_CLEAR_TASK);
                Activity app = startActivitySync(launch);
                waitForIdleSync();
                assertHotspotPairingScreen(app);
                assertWifiResolvedPeerFiltering(app);
                assertNearbyResultOwnership(app);
                assertQueuedRequestAbandoned(app);
                assertScannedRouteRecoveryAndRetry(app);
                finish(Activity.RESULT_OK, result);
                return;
            }
            if ("catalog-projects".equals(mode)) {
                Intent launch = new Intent().setClassName(context, "app.peerspec.phone.MainActivity")
                        .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK | Intent.FLAG_ACTIVITY_CLEAR_TASK);
                Activity app = startActivitySync(launch);
                waitForIdleSync();
                assertCatalogProjects(app);
                finish(Activity.RESULT_OK, result);
                return;
            }
            if ("reader-preview".equals(mode)) {
                Intent launch = new Intent().setClassName(context, "app.peerspec.phone.MainActivity")
                        .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK | Intent.FLAG_ACTIVITY_CLEAR_TASK);
                Activity app = startActivitySync(launch);
                waitForIdleSync();
                new ReaderPreviewFixture(this, app).run("true".equals(args.getString("screenshots")));
                finish(Activity.RESULT_OK, result);
                return;
            }
            if ("collision-preview".equals(mode)) {
                Intent launch = new Intent().setClassName(context, "app.peerspec.phone.MainActivity")
                        .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK | Intent.FLAG_ACTIVITY_CLEAR_TASK);
                Activity app = startActivitySync(launch);
                waitForIdleSync();
                assertNearbyResultOwnership(app, true);
                sendStatus(1, result);
                SystemClock.sleep(15_000);
                finish(Activity.RESULT_OK, result);
                return;
            }
            Intent launch = new Intent().setClassName(context, "app.peerspec.phone.MainActivity")
                    .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK | Intent.FLAG_ACTIVITY_CLEAR_TASK);
            Activity app = startActivitySync(launch);
            waitForIdleSync();
            if ("connections".equals(mode)) {
                new ConnectionsFixture(this, app).run("true".equals(args.getString("screenshots")));
                finish(Activity.RESULT_OK, result);
                return;
            }
            if ("model-picker".equals(mode)) {
                new ModelPickerFixture(this, app).run();
                finish(Activity.RESULT_OK, result);
                return;
            }
            if ("dictation-controls".equals(mode)) {
                assertDictationControls(app);
                finish(Activity.RESULT_OK, result);
                return;
            }
            if ("question-layout".equals(mode)) {
                assertQuestionLayout(app);
                finish(Activity.RESULT_OK, result);
                return;
            }
            if ("thread-navigation".equals(mode)) {
                assertThreadNavigation(app);
                finish(Activity.RESULT_OK, result);
                return;
            }
            if ("chat-images".equals(mode)) {
                new ImageFixture(this, app).run("true".equals(args.getString("screenshots")));
                finish(Activity.RESULT_OK, result);
                return;
            }
            if ("computer-store".equals(mode)) {
                new ComputerStoreFixture(app).run();
                finish(Activity.RESULT_OK, result);
                return;
            }
            if ("switch-computer".equals(mode)) {
                new SwitchComputerFixture(this, app).run("true".equals(args.getString("screenshots")));
                finish(Activity.RESULT_OK, result);
                return;
            }
            if ("work-review".equals(mode)) {
                new WorkFixture(this, app).run("true".equals(args.getString("screenshots")));
                finish(Activity.RESULT_OK, result);
                return;
            }
            if ("connection-cancel".equals(mode)) {
                assertConnectionCancellation(app);
                finish(Activity.RESULT_OK, result);
                return;
            }
            if ("self-advertisement".equals(mode)) {
                boolean verified = verifySelfAdvertisementRejected(app);
                String status = verified ? "self-advertisement-rejected" : "self-advertisement-unavailable";
                Log.i(TAG, status);
                result.putString("self_advertisement", status);
                finish(verified ? Activity.RESULT_OK : Activity.RESULT_CANCELED, result);
                return;
            }
            enterRealPairing(app);
            Log.i(TAG, "pairing-ui-entered");
            // Instrumentation.finish() terminates the target app. Keep the test driver independent
            // of the reader/chat flow until its own teardown force-stops the disposable target.
            new CountDownLatch(1).await(15, TimeUnit.MINUTES);
            finish(Activity.RESULT_OK, result);
        } catch (Exception failure) {
            // Report test locations without exception messages, which may contain pairing data.
            Throwable cause = failure;
            while (cause.getCause() != null && cause.getCause() != cause) cause = cause.getCause();
            result.putString("failure", cause.getClass().getSimpleName());
            int frame = 0;
            for (StackTraceElement site : cause.getStackTrace()) {
                if (site.getClassName().startsWith("app.peerspec.phone.")) {
                    result.putString("at" + frame++, site.getFileName() + ":" + site.getLineNumber());
                    if (frame == 3) break;
                }
            }
            Log.e(TAG, "fixture-failed-" + failure.getClass().getSimpleName());
            finish(Activity.RESULT_CANCELED, result);
        }
    }

    private void assertThreadNavigation(Activity app) throws Exception {
        var worker = (java.util.concurrent.ThreadPoolExecutor) field(app, "network").get(app);
        CountDownLatch release = new CountDownLatch(1);
        worker.submit(() -> { release.await(); return null; });
        try {
            ScrollView transcript = (ScrollView) field(app, "screenScroll").get(app);
            onMain(() -> {
                Field saved = field(app, "saved");
                var endpoint = saved.getType().getDeclaredConstructor(String.class, int.class, String.class);
                endpoint.setAccessible(true);
                saved.set(app, endpoint.newInstance("192.168.56.1", 37841, "ab".repeat(32)));
                Method thread = app.getClass().getDeclaredMethod("showThread", String.class, String.class,
                        String.class, field(app, "threadListPosition").getType());
                thread.setAccessible(true);
                Method discuss = app.getClass().getDeclaredMethod("openDocumentDiscussion", String.class,
                        String.class, String.class);
                discuss.setAccessible(true);
                field(app, "currentSpecification").set(app, "fixture-spec");
                field(app, "currentDocument").set(app, "requirements.md");
                thread.invoke(app, "fixture-spec", null, "Start new chat", null);
                EditText draft = (EditText) field(app, "composerView").get(app);
                draft.setText("My prompt");
                discuss.invoke(app, "Your agent", "Selected passage", null);
                namedView(app, "Selected passage", false);
                if (!"My prompt".contentEquals(((EditText) field(app, "composerView").get(app)).getText())) {
                    throw new IllegalStateException("The passage changed the prompt.");
                }
                thread.invoke(app, "fixture-spec", null, "Resume draft", null);
                namedView(app, "Selected passage", false);
                namedView(app, "Remove selected passage", true).performClick();
                if (field(app, "composerPassage").get(app) != null
                        || !"My prompt".contentEquals(((EditText) field(app, "composerView").get(app)).getText())) {
                    throw new IllegalStateException("Removing the passage changed the prompt.");
                }
                ((EditText) field(app, "composerView").get(app)).setText("");
                discuss.invoke(app, "Discuss document", "", "requirements.md");
                field(app, "currentDocument").set(app, null);
                thread.invoke(app, "fixture-spec", null, "Start new chat", null);
                if (!"requirements.md".equals(field(app, "composerDocumentPath").get(app))) {
                    throw new IllegalStateException("Opening the draft from Discussions lost its document.");
                }
                thread.invoke(app, "fixture-spec", "fixture-chat", "Review changes", null);
                Method control = app.getClass().getDeclaredMethod("updateRunControl", JSONObject.class);
                control.setAccessible(true);
                control.invoke(app, new JSONObject().put("run_id", "run-1").put("stop_requested", true));
                if (!"run-1".equals(field(app, "stoppingRun").get(app))) {
                    throw new IllegalStateException("Current stop status was ignored.");
                }
                control.invoke(app, new JSONObject().put("status", "working"));
                if (field(app, "stoppingRun").get(app) != null || field(app, "stoppableRun").get(app) != null) {
                    throw new IllegalStateException("An older PC inherited a stop action.");
                }
                JSONArray messages = new JSONArray();
                for (int i = 1; i <= 28; i++) {
                    messages.put(new JSONObject().put("ordinal", i).put("author", i % 2 == 1 ? "local-human" : "codex:test")
                            .put("text", i % 2 == 1 ? "Which documents changed?" : "The requirements and the test plan."));
                }
                messages.getJSONObject(0).put("attachments", new JSONArray()
                        .put(new JSONObject().put("name", "receipt.pdf").put("bytes", 42)));
                Class<?> page = field(app, "latestPage").getType();
                var snapshot = page.getDeclaredConstructor(long.class, Long.class, boolean.class);
                snapshot.setAccessible(true);
                Method render = app.getClass().getDeclaredMethod("renderMessages", JSONArray.class, page, boolean.class);
                render.setAccessible(true);
                render.invoke(app, messages, snapshot.newInstance(0L, 28L, false), false);
                Method composer = app.getClass().getDeclaredMethod("renderComposer", String.class, String.class);
                composer.setAccessible(true);
                composer.invoke(app, "fixture-spec", "fixture-chat");
                return null;
            });
            waitForIdleSync();
            View jump = onMain(() -> {
                transcript.scrollTo(0, 0);
                return namedView(app, "Jump to latest message", true);
            });
            waitForIdleSync();
            if ("true".equals(args.getString("screenshots"))) {
                android.graphics.Bitmap image = getUiAutomation().takeScreenshot();
                try (var output = new java.io.FileOutputStream(new java.io.File(app.getExternalCacheDir(), "thread.png"))) {
                    image.compress(android.graphics.Bitmap.CompressFormat.PNG, 100, output);
                } finally { image.recycle(); }
            }
            onMain(() -> {
                fullBounds(jump);
                if (!transcript.canScrollVertically(1) || !jump.performClick() || transcript.canScrollVertically(1)
                        || jump.isShown()) throw new IllegalStateException("Jump did not reach the latest message.");
                transcript.scrollTo(0, 0);
                if (!jump.isShown()) throw new IllegalStateException("Jump was unavailable after scrolling up.");
                namedView(app, "receipt.pdf · " + android.text.format.Formatter.formatShortFileSize(app, 42), true);
                assertApprovalStatus(app);
                assertThreadLimit(app);
                return null;
            });
        } finally {
            worker.getQueue().clear();
            release.countDown();
        }
    }

    private void assertApprovalStatus(Activity app) throws Exception {
        Method status = app.getClass().getDeclaredMethod("updateApprovalStatus", JSONObject.class);
        status.setAccessible(true);
        Field mode = field(app, "composerMode");
        Method choose = app.getClass().getDeclaredMethod("chooseComposerMode", mode.getType(), String.class);
        choose.setAccessible(true);
        Field chat = mode.getType().getDeclaredField("CHAT");
        Field agent = mode.getType().getDeclaredField("ANSWER_ONLY");
        chat.setAccessible(true);
        agent.setAccessible(true);
        EditText draft = (EditText) field(app, "composerView").get(app);
        View send = (View) field(app, "sendButton").get(app);
        View notice = (View) field(app, "approvalNotice").get(app);
        choose.invoke(app, agent.get(null), "approval-fixture");
        draft.setText("Check the receipt.");
        status.invoke(app, new JSONObject().put("commands_allowed", true));
        if (send.isEnabled() || !notice.isShown()) throw new IllegalStateException("Auto-approval allowed a phone run.");
        choose.invoke(app, chat.get(null), "approval-fixture");
        if (!send.isEnabled() || notice.isShown()) throw new IllegalStateException("Auto-approval blocked Chat.");
        choose.invoke(app, agent.get(null), "approval-fixture");
        status.invoke(app, new JSONObject().put("commands_allowed", false));
        if (!send.isEnabled() || notice.isShown() || !"Check the receipt.".contentEquals(draft.getText())) {
            throw new IllegalStateException("PC policy refresh failed to restore the agent draft.");
        }
        draft.setText("");
    }

    private void assertThreadLimit(Activity app) throws Exception {
        Method data = app.getClass().getDeclaredMethod("responseData", JSONObject.class);
        Method show = app.getClass().getDeclaredMethod("showError", Exception.class, Runnable.class);
        data.setAccessible(true);
        show.setAccessible(true);
        try {
            data.invoke(app, new JSONObject().put("ok", false).put("error", "limit reached"));
            throw new IllegalStateException("Accepted a rejected response");
        } catch (java.lang.reflect.InvocationTargetException error) {
            if (!(error.getCause() instanceof java.io.IOException limit)) throw error;
            show.invoke(app, limit, (Runnable) () -> { throw new AssertionError("Retried an oversized page"); });
        }
        namedView(app, "This exceeds the phone’s size limit. Open it on your PC.", false);
        if (!"ONLINE".equals(field(app, "connectionState").get(app).toString())
                || field(app, "reconnectCheck").get(app) != null
                || ((android.view.ViewGroup) field(app, "statusActions").get(app)).getChildCount() != 1) {
            throw new IllegalStateException("A message limit was treated as a network failure.");
        }
    }

    private void assertConnectionCancellation(Activity app) throws Exception {
        String device = requiredArgument("computer");
        ExecutorService network = (ExecutorService) field(app, "network").get(app);
        int progressId = app.getResources().getIdentifier("connection_progress", "id", app.getPackageName());
        for (boolean systemBack : new boolean[]{false, true}) {
            runOnMainSync(() -> {
                // Dispatch the second action in the same UI turn so a fast PC cannot finish first.
                View connect = namedView(app, "Connect to " + device, true);
                if (!connect.isEnabled()) throw new IllegalStateException("Saved PC is disabled.");
                connect.performClick();
                View progress = app.findViewById(progressId);
                if (!(progress instanceof ProgressBar bar) || !bar.isShown() || !bar.isIndeterminate()) {
                    throw new IllegalStateException("Opening a saved PC did not show indeterminate progress.");
                }
                if (systemBack) app.onBackPressed();
                else if (!namedView(app, "Cancel", true).performClick()) throw new IllegalStateException("Cancel is disabled.");
            });
            network.submit(() -> {}).get(10, TimeUnit.SECONDS);
            waitForIdleSync();
            runOnMainSync(() -> {
                namedView(app, "Connections", false);
                namedView(app, "Connect to " + device, true);
            });
        }
    }

    static View namedView(Activity app, String label, boolean clickable) {
        ArrayList<View> candidates = new ArrayList<>();
        app.getWindow().getDecorView().findViewsWithText(candidates, label,
                View.FIND_VIEWS_WITH_TEXT | View.FIND_VIEWS_WITH_CONTENT_DESCRIPTION);
        for (View view : candidates) {
            boolean matches = label.equals(view.getContentDescription())
                    || view instanceof TextView text && label.contentEquals(text.getText());
            if (!matches || !view.isShown()) continue;
            while (clickable && !view.isClickable() && view.getParent() instanceof View parent) view = parent;
            if (!clickable || view.isClickable()) return view;
        }
        throw new IllegalStateException("Missing visible view: " + label);
    }

    /** Exercise the actual composer layout with fixture speech states, independent of installed language packs. */
    private void assertDictationControls(Activity app) throws Exception {
        var worker = (java.util.concurrent.ThreadPoolExecutor) field(app, "network").get(app);
        CountDownLatch release = new CountDownLatch(1);
        worker.submit(() -> { release.await(); return null; });
        try {
            onMain(() -> {
                Field saved = field(app, "saved");
                var endpoint = saved.getType().getDeclaredConstructor(String.class, int.class, String.class);
                endpoint.setAccessible(true);
                saved.set(app, endpoint.newInstance("192.168.56.1", 37841, "ab".repeat(32)));
                return null;
            });
            checkRecordingFooter(app);
        } finally {
            worker.getQueue().clear();
            release.countDown();
        }
    }

    private void checkRecordingFooter(Activity app) throws Exception {
        View mic = onMain(() -> {
            Class<?> position = app.getClassLoader().loadClass("app.peerspec.phone.MainActivity$DiscussionListPosition");
            Method showThread = app.getClass().getDeclaredMethod("showThread", String.class, String.class, String.class, position);
            showThread.setAccessible(true);
            showThread.invoke(app, "dictation-ui-fixture", null, "Review a specification", null);
            return namedView(app, "Dictate", true);
        });
        Object footer = mic.getParent().getParent();
        Class<?> phaseType = app.getClassLoader().loadClass("app.peerspec.phone.ComposerDictation$Phase");
        Method show = footer.getClass().getDeclaredMethod("showDictation", phaseType);
        show.setAccessible(true);
        Method volume = footer.getClass().getDeclaredMethod("showSoundLevel", float.class);
        volume.setAccessible(true);
        String[] labels = {"Starting mic…", "Listening", "Finishing…"};
        String[] phases = {"STARTING", "LISTENING", "FINISHING"};
        for (int i = 0; i < phases.length; i++) {
            Field constant = phaseType.getDeclaredField(phases[i]);
            constant.setAccessible(true);
            Object phase = constant.get(null);
            String label = labels[i];
            onMain(() -> {
                show.invoke(footer, phase);
                if (label.equals("Listening")) {
                    for (float rms : new float[]{2, 6, 10, 4, 7}) volume.invoke(footer, rms);
                }
                return null;
            });
            waitForIdleSync();
            onMain(() -> {
                View status = namedView(app, label, false);
                View cancel = namedView(app, "Cancel dictation", true);
                View stop = namedView(app, "Stop dictation and keep the text", true);
                int minimum = Math.round(48 * app.getResources().getDisplayMetrics().density);
                for (View action : new View[]{cancel, stop}) {
                    if (!(action instanceof android.widget.ImageButton)
                            || action.getWidth() < minimum || action.getHeight() < minimum
                            || !android.text.TextUtils.equals(action.getTooltipText(), action.getContentDescription())) {
                        throw new IllegalStateException("Recording actions need named 48dp touch targets");
                    }
                }
                if (mic.isShown() || !cancel.isEnabled() || stop.isEnabled() != label.equals("Listening")) {
                    throw new IllegalStateException("Unexpected recording controls for " + label);
                }
                Rect bounds = new Rect();
                for (View control : new View[]{status, cancel, stop}) {
                    if (!control.getGlobalVisibleRect(bounds) || bounds.width() != control.getWidth()
                            || bounds.height() != control.getHeight()) throw new IllegalStateException("Clipped " + label);
                }
                return null;
            });
            if (label.equals("Listening") && "true".equals(args.getString("screenshots"))) {
                android.graphics.Bitmap image = getUiAutomation().takeScreenshot();
                try (java.io.FileOutputStream output = new java.io.FileOutputStream(
                        new java.io.File(app.getExternalCacheDir(), "dictation-listening.png"))) {
                    if (!image.compress(android.graphics.Bitmap.CompressFormat.PNG, 100, output)) {
                        throw new IllegalStateException("Could not capture the recording controls");
                    }
                } finally {
                    image.recycle();
                }
            }
        }
        Field idleState = phaseType.getDeclaredField("IDLE");
        idleState.setAccessible(true);
        Object idle = idleState.get(null);
        onMain(() -> { show.invoke(footer, idle); namedView(app, "Dictate", true); return null; });
        waitForIdleSync();
        checkDictationLanguages(app, mic);
    }

    private void checkDictationLanguages(Activity app, View mic) throws Exception {
        Object dictation = onMain(() -> field(app, "dictation").get(app));
        Method request = dictation.getClass().getDeclaredMethod("recognitionRequest");
        request.setAccessible(true);
        Intent intent = onMain(() -> (Intent) request.invoke(dictation));
        if (intent.hasExtra(android.speech.RecognizerIntent.EXTRA_LANGUAGE)
                || intent.getBooleanExtra(android.speech.RecognizerIntent.EXTRA_MASK_OFFENSIVE_WORDS, true)
                || !android.speech.RecognizerIntent.FORMATTING_OPTIMIZE_QUALITY.equals(
                        intent.getStringExtra(android.speech.RecognizerIntent.EXTRA_ENABLE_FORMATTING))) {
            throw new IllegalStateException("Expected formatted device-language dictation.");
        }
        selectDictationLanguage(mic, "Serbian (srpski)");
        onMain(() -> {
            Intent serbian = (Intent) request.invoke(dictation);
            if (!"sr-RS".equals(serbian.getStringExtra(android.speech.RecognizerIntent.EXTRA_LANGUAGE))) {
                throw new IllegalStateException("Serbian dictation must request sr-RS.");
            }
            // Exercise the real unavailable path without opening a microphone on a capable device.
            if (!android.speech.SpeechRecognizer.isOnDeviceRecognitionAvailable(app)) {
                mic.performClick();
                namedView(app, "On-device dictation is unavailable on this phone.", false);
                if (field(app, "microphonePermissionOwner").get(app) != null) {
                    throw new IllegalStateException("An unavailable recognizer requested microphone access.");
                }
            }
            return null;
        });
        selectDictationLanguage(mic, "Device language");
        Intent reset = onMain(() -> (Intent) request.invoke(dictation));
        if (reset.hasExtra(android.speech.RecognizerIntent.EXTRA_LANGUAGE)) {
            throw new IllegalStateException("Selecting device language kept the Serbian override.");
        }
    }

    private void selectDictationLanguage(View mic, String language) throws Exception {
        if (!onMain(mic::performLongClick)) throw new IllegalStateException("Missing microphone language menu.");
        long deadline = SystemClock.elapsedRealtime() + 4_000;
        do {
            waitForIdleSync();
            var root = getUiAutomation().getRootInActiveWindow();
            if (root != null) {
                for (var label : root.findAccessibilityNodeInfosByText(language)) {
                    var row = label;
                    while (row != null && !row.isClickable()) row = row.getParent();
                    if (row != null && row.performAction(android.view.accessibility.AccessibilityNodeInfo.ACTION_CLICK)) {
                        waitForIdleSync();
                        return;
                    }
                }
            }
            SystemClock.sleep(40);
        } while (SystemClock.elapsedRealtime() < deadline);
        throw new IllegalStateException("Missing dictation language " + language);
    }

    private void seedRecovery(Context context) {
        String host = requiredArgument("host");
        String pin = requiredArgument("pin");
        String session = requiredArgument("session");
        if (!"192.168.56.1".equals(host)
                || !pin.matches("[0-9a-f]{64}")
                || !session.matches("[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}")) {
            throw new IllegalArgumentException("Recovery seed must use the isolated endpoint and canonical session.");
        }
        boolean saved = context.getSharedPreferences("phone_connection", Context.MODE_PRIVATE)
                .edit()
                .remove("host")
                .remove("port")
                .remove("pin")
                .remove("computer_name")
                .putString("finish_host", host)
                .putString("finish_pin", pin)
                .putString("finish_session", session)
                .commit();
        if (!saved) throw new IllegalStateException("Recovery seed could not be persisted.");
    }

    private void assertRecovered(Context context) {
        String host = requiredArgument("host");
        String pin = requiredArgument("pin");
        long deadline = SystemClock.elapsedRealtime() + 10_000L;
        while (SystemClock.elapsedRealtime() < deadline) {
            android.content.SharedPreferences preferences =
                    context.getSharedPreferences("phone_connection", Context.MODE_PRIVATE);
            if (host.equals(preferences.getString("host", null))
                    && pin.equals(preferences.getString("pin", null))
                    && preferences.getInt("port", 0) == 37841
                    && !preferences.contains("finish_session")) {
                return;
            }
            SystemClock.sleep(100L);
        }
        throw new IllegalStateException("The recovery receipt was not consumed.");
    }

    private void assertIdentityReset(Context context) throws Exception {
        Class<?> type = context.getClassLoader().loadClass("app.peerspec.phone.PhoneClient");
        Class<?> linksType = context.getClassLoader().loadClass("app.peerspec.phone.HotspotLinks");
        Constructor<?> source = linksType.getDeclaredConstructor(Context.class);
        source.setAccessible(true);
        Object links = source.newInstance(context);
        Constructor<?> constructor = type.getDeclaredConstructor(Context.class, linksType);
        constructor.setAccessible(true);
        constructor.newInstance(context, links);

        SharedPreferences preferences = context.getSharedPreferences("phone_connection", Context.MODE_PRIVATE);
        String host = "192.168.56.1";
        String pin = "ab".repeat(32);
        if (!preferences.edit().putString("host", host).putInt("port", 37841)
                .putString("pin", pin).putString("computer_name", "Fixture computer").putString("finish_host", host)
                .putString("finish_pin", pin)
                .putString("finish_session", "00000000-0000-0000-0000-000000000001")
                .commit()) {
            throw new IllegalStateException("Could not seed a saved endpoint and receipt.");
        }
        // Reopening with an intact v2 alias must preserve a previously approved endpoint.
        constructor.newInstance(context, links);
        if (!host.equals(preferences.getString("host", null))
                || !preferences.contains("finish_session")) {
            throw new IllegalStateException("An intact identity lost its saved connection.");
        }

        KeyStore keyStore = KeyStore.getInstance("AndroidKeyStore");
        keyStore.load(null);
        String alias = "peer-spec-phone-identity-v2";
        byte[] oldKey = keyStore.getCertificate(alias).getPublicKey().getEncoded();
        keyStore.deleteEntry(alias);
        constructor.newInstance(context, links);
        byte[] newKey = keyStore.getCertificate(alias).getPublicKey().getEncoded();
        if (Arrays.equals(oldKey, newKey)
                || preferences.contains("host") || preferences.contains("port")
                || preferences.contains("pin") || preferences.contains("computer_name") || preferences.contains("finish_host")
                || preferences.contains("finish_pin") || preferences.contains("finish_session")) {
            throw new IllegalStateException("A replacement identity retained stale admission state.");
        }
    }

    /** Drive the real form with two hotspot snapshots; this fixture does not emulate tethering. */
    private void assertHotspotPairingScreen(Activity app) throws Exception {
        Object links = field(app, "hotspotLinks").get(app);
        Field effective = field(links, "effective");
        Field wifi = field(app, "currentWifiLink");
        Field discovery = field(app, "discovery");
        Field address = field(app, "pairingAddress");
        Field input = field(app, "pairingLinkInput");
        Method nearby = app.getClass().getDeclaredMethod("showNearby");
        Method changes = app.getClass().getDeclaredMethod("localLinksChanged");
        nearby.setAccessible(true);
        changes.setAccessible(true);
        Class<?> type = app.getClassLoader().loadClass("app.peerspec.phone.HotspotNetwork");
        Constructor<?> source = type.getDeclaredConstructor(String.class, String.class, int.class);
        source.setAccessible(true);
        Object first = source.newInstance("fixture0", "192.168.43.1", 24);
        Object second = source.newInstance("fixture0", "192.168.55.1", 24);
        runOnMainSync(() -> {
            try {
                Object originalWifi = wifi.get(app);
                Object originalHotspots = effective.get(links);
                try {
                    wifi.set(app, null);
                    effective.set(links, java.util.List.of(first));
                    nearby.invoke(app);
                    View root = app.getWindow().getDecorView();
                    java.util.ArrayList<View> actions = new java.util.ArrayList<>();
                    root.findViewsWithText(actions, "Use a pairing link", View.FIND_VIEWS_WITH_CONTENT_DESCRIPTION);
                    actions.removeIf(view -> !view.isClickable());
                    if (discovery.get(app) != null || actions.size() != 1 || !actions.get(0).performClick()) {
                        throw new IllegalStateException("A hotspot must offer link pairing without starting discovery.");
                    }
                    TextView displayedAddress = (TextView) address.get(app);
                    if (displayedAddress.isShown() || !namedView(app, "Show phone address", true).performClick()
                            || !displayedAddress.isShown()) {
                        throw new IllegalStateException("Manual address details require an explicit reveal.");
                    }
                    EditText form = (EditText) input.get(app);
                    if (!"192.168.43.1".contentEquals(displayedAddress.getText())) {
                        throw new IllegalStateException("The link form did not display the hotspot address.");
                    }
                    form.setText("unfinished pairing link");
                    effective.set(links, java.util.List.of(second));
                    changes.invoke(app);
                    if (!"192.168.55.1".contentEquals(displayedAddress.getText())) {
                        throw new IllegalStateException("The link form kept the old hotspot address.");
                    }
                    effective.set(links, java.util.List.of());
                    changes.invoke(app);
                    if (!"No local connection".contentEquals(displayedAddress.getText())
                            || input.get(app) != form || !"unfinished pairing link".contentEquals(form.getText())) {
                        throw new IllegalStateException("A link change lost the draft or kept an unavailable address.");
                    }
                } finally {
                    wifi.set(app, originalWifi);
                    effective.set(links, originalHotspots);
                    nearby.invoke(app);
                }
            } catch (ReflectiveOperationException error) {
                throw new IllegalStateException(error);
            }
        });
    }

    static Field field(Object target, String name) throws NoSuchFieldException {
        Field value = target.getClass().getDeclaredField(name);
        value.setAccessible(true);
        return value;
    }

    /** Measures the real question controls before and after opening the software keyboard. */
    private void assertQuestionLayout(Activity app) throws Exception {
        String prompt = "Read the full question.\n".repeat(10) + "Which wording should we keep?";
        String description = "Consider the original wording alongside the proposed replacement. ".repeat(8)
                + "Include the final sentence.";
        String optionText = "Keep the original\n" + description;
        JSONObject question = new JSONObject().put("run_id", "layout-run").put("request_id", "layout-question")
                .put("revision", 1).put("questions", new JSONArray()
                        .put(new JSONObject().put("id", "wording").put("question", prompt).put("is_other", true)
                                .put("options", new JSONArray().put(new JSONObject()
                                        .put("label", "Keep the original").put("description", description))))
                        .put(new JSONObject().put("id", "reason").put("question", "Why?").put("is_other", true)
                                .put("options", new JSONArray().put(new JSONObject().put("label", "Style")))));
        Method render = app.getClass().getDeclaredMethod("renderPendingQuestion", JSONObject.class);
        render.setAccessible(true);
        LinearLayout body = (LinearLayout) field(app, "pendingQuestionDock").get(app);
        ScrollView scroll = (ScrollView) body.getParent();
        View submit = (View) field(app, "pendingQuestionSubmit").get(app);
        View transcript = (View) field(app, "screenScroll").get(app);
        try {
            CountDownLatch laidOut = new CountDownLatch(1);
            onMain(() -> {
                Field saved = field(app, "saved");
                Constructor<?> endpoint = saved.getType().getDeclaredConstructor(String.class, int.class, String.class);
                endpoint.setAccessible(true);
                saved.set(app, endpoint.newInstance("192.168.56.1", 37841, "ab".repeat(32)));
                field(app, "currentSpecification").set(app, "question-spec");
                field(app, "currentDiscussion").set(app, "question-discussion");
                field(app, "stoppableRun").set(app, "layout-run");
                body.addOnLayoutChangeListener((v, l, t, r, b, ol, ot, or, ob) -> laidOut.countDown());
                render.invoke(app, question);
                return null;
            });
            if (!laidOut.await(5, TimeUnit.SECONDS)) throw new IllegalStateException("Question layout timed out.");
            onMain(() -> {
                assertWrappedQuestionText((TextView) namedView(app, prompt, false), 11);
                RadioButton choice = (RadioButton) namedView(app, optionText, true);
                assertWrappedQuestionText(choice, 4);
                if (!optionText.contentEquals(choice.createAccessibilityNodeInfo().getText())) {
                    throw new IllegalStateException("The option description is missing from accessibility.");
                }
                Rect before = fullBounds(submit);
                scroll.scrollTo(0, body.getHeight());
                if (scroll.getScrollY() == 0 || !before.equals(fullBounds(submit)) || submit.isEnabled()) {
                    throw new IllegalStateException("Scrolling moved the submit button or enabled incomplete answers.");
                }
                choice.performClick();
                if (!((RadioButton) namedView(app, optionText, true)).isChecked()) {
                    throw new IllegalStateException("The selected answer is not checked.");
                }
                EditText answer = openLastCustomAnswer(body);
                answer.setText("Keep the wording.");
                return null;
            });
            long deadline = SystemClock.elapsedRealtime() + 5_000;
            while (!onMain(() -> scroll.getRootWindowInsets().isVisible(WindowInsets.Type.ime()))) {
                if (SystemClock.elapsedRealtime() >= deadline) {
                    throw new IllegalStateException("Enable the emulator software keyboard to check question layout.");
                }
                SystemClock.sleep(60);
            }
            waitForIdleSync();
            onMain(() -> {
                fullBounds(submit);
                fullBounds(scroll);
                fullBounds(transcript);
                if (!submit.isEnabled()) throw new IllegalStateException("Complete answers cannot be sent.");
                return null;
            });
            assertPendingAnswerDelivery(app, question, render, body, submit, optionText);
        } finally {
            runOnMainSync(app::finish);
        }
    }

    private void assertQuestionDraft(Activity app, JSONObject wire, Method render, View submit, String optionText)
            throws Exception {
        namedView(app, "Your agent has a question", false);
        Object retained = app.onRetainNonConfigurationInstance();
        var drafts = (java.util.Map<?, ?>) field(retained, "questionDrafts").get(retained);
        EditText previous = (EditText) namedView(app, "Keep the wording.", false);
        if (previous.isSaveEnabled() || !drafts.containsValue(field(app, "pendingQuestion").get(app))) {
            throw new IllegalStateException("Rotation did not retain the answer in memory only.");
        }
        Method clear = app.getClass().getDeclaredMethod("clearScreen");
        clear.setAccessible(true);
        clear.invoke(app);
        field(app, "currentDiscussion").set(app, "other-discussion");
        render.invoke(app, wire);
        if (submit.isEnabled() || ((RadioButton) namedView(app, optionText, false)).isChecked()) {
            throw new IllegalStateException("Answers crossed discussion boundaries.");
        }
        clear.invoke(app);
        field(app, "currentDiscussion").set(app, "question-discussion");
        field(app, "stoppableRun").set(app, "newer-run");
        render.invoke(app, wire);
        previous.setText("Late input");
        namedView(app, "Question from an earlier run", false);
        namedView(app, "Keep the wording.", false);
        if (!submit.isEnabled() || !((RadioButton) namedView(app, optionText, false)).isChecked()) {
            throw new IllegalStateException("Navigation lost the answer draft.");
        }
    }

    /** Hold the transport queue and deliver replies explicitly to exercise slow and stale acknowledgments. */
    private void assertPendingAnswerDelivery(Activity app, JSONObject wire, Method render, LinearLayout body,
            View submit, String optionText) throws Exception {
        java.util.concurrent.ThreadPoolExecutor network = (java.util.concurrent.ThreadPoolExecutor) field(app, "network").get(app);
        CountDownLatch release = new CountDownLatch(1);
        network.submit(() -> { release.await(); return null; });
        try {
            onMain(() -> {
                field(app, "pollingActive").setBoolean(app, false);
                assertQuestionDraft(app, wire, render, submit, optionText);
                Field pending = field(app, "pendingQuestion");
                Object original = pending.get(app);
                Method finish = app.getClass().getDeclaredMethod("finishQuestionSubmission", pending.getType(), String.class);
                finish.setAccessible(true);
                submit.performClick();
                if (network.getQueue().isEmpty() || submit.isEnabled()
                        || namedView(app, optionText, false).isEnabled()
                        || namedView(app, "Keep the wording.", false).isEnabled()) {
                    throw new IllegalStateException("Answers can still change while delivery is pending.");
                }
                finish.invoke(app, original, "Choose again or retry.");
                if (!submit.isEnabled() || !namedView(app, "Keep the wording.", false).isEnabled()
                        || !((RadioButton) namedView(app, optionText, false)).isChecked()) {
                    throw new IllegalStateException("Retry lost the selected or typed answers.");
                }
                submit.performClick();
                render.invoke(app, new JSONObject(wire.toString()).put("revision", 2));
                Object revised = pending.get(app);
                finish.invoke(app, original, null);
                finish.invoke(app, original, "Late failure");
                if (pending.get(app) != revised || !namedView(app, optionText, false).isEnabled() || submit.isEnabled()
                        || !((java.util.Map<?, ?>) field(app, "questionDrafts").get(app)).isEmpty()) {
                    throw new IllegalStateException("An earlier reply changed the revised question.");
                }
                namedView(app, optionText, true).performClick();
                EditText answer = openLastCustomAnswer(body);
                answer.setText("Revised answer");
                submit.performClick();
                finish.invoke(app, revised, null);
                if (pending.get(app) != null || body.getChildCount() != 0 || submit.isShown()
                        || !((java.util.Map<?, ?>) field(app, "questionDrafts").get(app)).isEmpty()) {
                    throw new IllegalStateException("Confirmed answers remained editable until the next poll.");
                }
                answer.setText("Late IME update");
                return null;
            });
        } finally {
            network.getQueue().clear();
            release.countDown();
        }
    }

    private static EditText openLastCustomAnswer(LinearLayout body) {
        View other = body.getChildAt(body.getChildCount() - 1);
        if (!"Answer something else".contentEquals(other.getContentDescription()) || !other.performClick()
                || !(body.getChildAt(body.getChildCount() - 1) instanceof EditText answer) || !answer.hasFocus()) {
            throw new IllegalStateException("Choosing a custom answer did not focus that question’s editor.");
        }
        return answer;
    }

    private static void assertWrappedQuestionText(TextView view, int minimumLines) {
        android.text.Layout layout = view.getLayout();
        int last = layout.getLineCount() - 1;
        if (last + 1 < minimumLines || layout.getEllipsisCount(last) != 0
                || layout.getLineEnd(last) != view.length()
                || layout.getLineBottom(last) > view.getHeight() - view.getCompoundPaddingTop() - view.getCompoundPaddingBottom()) {
            throw new IllegalStateException("Question text is truncated.");
        }
    }

    private static Rect fullBounds(View view) {
        Rect visible = new Rect();
        if (!view.getGlobalVisibleRect(visible) || visible.height() != view.getHeight() || visible.height() == 0) {
            throw new IllegalStateException("A question or transcript control is vertically clipped.");
        }
        return visible;
    }

    <T> T onMain(Callable<T> call) throws Exception {
        FutureTask<T> result = new FutureTask<>(call);
        runOnMainSync(result);
        return result.get();
    }

    /** Exercises compact project rows and search against a local catalog response. */
    private void assertCatalogProjects(Activity app) throws Exception {
        JSONObject catalog = new JSONObject();
        JSONArray specifications = new JSONArray();
        for (int index = 1; index <= 7; index++) {
            specifications.put(new JSONObject().put("id", "alpha-" + index)
                    .put("title", "Spec " + index));
        }
        catalog.put("projects", new JSONArray()
                .put(new JSONObject().put("id", "alpha").put("title", "Alpha")
                        .put("specifications", specifications))
                .put(new JSONObject().put("id", "beta").put("title", "Beta")
                        .put("specifications", new JSONArray().put(
                                new JSONObject().put("id", "beta-1").put("title", "Other")))));
        catalog.put("standalone_specifications", new JSONArray().put(
                new JSONObject().put("id", "standalone-1").put("title", "Loose spec")));
        JSONObject renamedCatalog = new JSONObject(catalog.toString());
        renamedCatalog.getJSONArray("projects").getJSONObject(0).put("title", "Renamed Alpha");
        renamedCatalog.getJSONArray("projects").put(new JSONObject().put("id", "gamma").put("title", "Gamma")
                .put("specifications", new JSONArray()));
        Class<?> catalogType = app.getClassLoader().loadClass("app.peerspec.phone.PhoneCatalog");
        Method read = catalogType.getDeclaredMethod("read", JSONObject.class);
        read.setAccessible(true);
        Object refreshed = read.invoke(null, renamedCatalog);
        Class<?> endpointType = app.getClassLoader().loadClass("app.peerspec.phone.PhoneClient$SavedConnection");
        Constructor<?> endpoint = endpointType.getDeclaredConstructor(String.class, int.class, String.class);
        endpoint.setAccessible(true);
        Object fake = endpoint.newInstance("192.168.56.1", 37841, "ef".repeat(32));
        String pin = "ef".repeat(32);
        android.content.SharedPreferences preferences = app.getPreferences(Context.MODE_PRIVATE);
        if (!preferences.edit().putString(pin + ":recentSpec", "alpha-7")
                .putString(pin + ":recentPath", "design.md")
                .putString(pin + ":recentTitle", "Design").commit()) {
            throw new IllegalStateException("Could not seed the local Continue reading fixture.");
        }
        Field saved = field(app, "saved");
        Field groups = field(app, "catalogGroups");
        Field recent = field(app, "catalogRecent");
        Field searchField = field(app, "catalogSearchField");
        Field choices = field(app, "catalogChoices");
        Field page = field(app, "page");
        Method showCatalog = app.getClass().getDeclaredMethod("showCatalog", JSONObject.class);
        Method render = app.getClass().getDeclaredMethod("renderCatalog", catalogType);
        Method openSearch = app.getClass().getDeclaredMethod("openCatalogSearch");
        Method closeSearch = app.getClass().getDeclaredMethod("closeCatalogSearch");
        Method retain = app.getClass().getDeclaredMethod("onRetainNonConfigurationInstance");
        for (Method method : new Method[]{showCatalog, render, openSearch, closeSearch, retain}) {
            method.setAccessible(true);
        }
        try {
            runOnMainSync(() -> {
                try {
                    field(app, "pollingActive").setBoolean(app, false);
                    saved.set(app, fake);
                    showCatalog.invoke(app, catalog);
                    java.util.List<?> listed = (java.util.List<?>) groups.get(app);
                    if (listed.size() != 3) throw new IllegalStateException("Catalog groups are missing.");
                    Object alpha = listed.get(0);
                    Object beta = listed.get(1);
                    View heading = catalogPart(alpha, "heading");
                    View more = catalogPart(alpha, "footer");
                    assertCatalogRows(alpha, "Spec 1", "Spec 2", "Spec 3", "Spec 4", "Spec 5");
                    if (more.getVisibility() != View.VISIBLE
                            || ((LinearLayout) recent.get(app)).getVisibility() != View.VISIBLE) {
                        throw new IllegalStateException("Projects did not start with five and Continue reading.");
                    }
                    heading.performClick();
                    assertCatalogRows(alpha);
                    if (more.getVisibility() != View.GONE) {
                        throw new IllegalStateException("The project title did not collapse its specifications.");
                    }
                    openSearch.invoke(app);
                    EditText query = (EditText) searchField.get(app);
                    query.setText("Spec 7");
                    assertCatalogRows(alpha, "Spec 7");
                    assertCatalogRows(beta);
                    if (catalogPart(beta, "root").getVisibility() != View.GONE
                            || more.getVisibility() != View.GONE) {
                        throw new IllegalStateException("Search did not reveal a hidden specification.");
                    }
                    query.setText("");
                    assertCatalogRows(alpha);
                    closeSearch.invoke(app);
                    heading.performClick();
                    more.performClick();
                    assertCatalogRows(alpha, "Spec 1", "Spec 2", "Spec 3", "Spec 4", "Spec 5", "Spec 6", "Spec 7");
                    if (((LinearLayout) recent.get(app)).getVisibility() != View.VISIBLE) {
                        throw new IllegalStateException("Show more hid a specification or Continue reading.");
                    }
                    openSearch.invoke(app);
                    EditText liveQuery = (EditText) searchField.get(app);
                    liveQuery.setText("Gamma");
                    liveQuery.setSelection(2);
                    render.invoke(app, refreshed);
                    Object empty = ((java.util.List<?>) groups.get(app)).get(2);
                    if (catalogPart(empty, "root").getVisibility() != View.VISIBLE
                            || !"No specifications available".contentEquals(((TextView) catalogPart(empty, "footer")).getText())
                            || searchField.get(app) != liveQuery || liveQuery.getSelectionStart() != 2) {
                        throw new IllegalStateException("Live catalog refresh lost search or hid the newly added empty project.");
                    }
                    render.invoke(app, read.invoke(null, renamedCatalog));
                    if (((java.util.List<?>) groups.get(app)).get(2) != empty) {
                        throw new IllegalStateException("An unchanged catalog replaced the visible project rows.");
                    }
                    closeSearch.invoke(app);
                    Object renamed = ((java.util.List<?>) groups.get(app)).get(0);
                    assertCatalogRows(renamed, "Spec 1", "Spec 2", "Spec 3", "Spec 4", "Spec 5", "Spec 6", "Spec 7");
                    if (!"Renamed Alpha".contentEquals(
                                    ((TextView) catalogPart(renamed, "heading")).getText())) {
                        throw new IllegalStateException("A catalog reload lost the project-ID choice.");
                    }
                    Object retained = retain.invoke(app);
                    Method retainedChoices = retained.getClass().getDeclaredMethod("choices");
                    retainedChoices.setAccessible(true);
                    if (retainedChoices.invoke(retained) != choices.get(app)) {
                        throw new IllegalStateException("Rotation did not retain project choices in memory.");
                    }
                    Object home = Arrays.stream(page.getType().getEnumConstants())
                            .filter(value -> "HOME".equals(value.toString()))
                            .findFirst().orElseThrow();
                    Object catalogPage = page.get(app);
                    page.set(app, home);
                    try {
                        Object fromHome = retain.invoke(app);
                        if (fromHome == null || retainedChoices.invoke(fromHome) != choices.get(app)) {
                            throw new IllegalStateException("Returning home lost choices on rotation.");
                        }
                    } finally {
                        page.set(app, catalogPage);
                    }
                } catch (ReflectiveOperationException error) {
                    throw new IllegalStateException(error);
                }
            });
            for (int index = 8; index <= 40; index++) {
                specifications.put(new JSONObject().put("id", "alpha-" + index).put("title", "Spec " + index));
            }
            assertCatalogSearchBack(app, read.invoke(null, catalog), render);
        } finally {
            runOnMainSync(app::finish);
            preferences.edit().remove(pin + ":recentSpec").remove(pin + ":recentPath")
                    .remove(pin + ":recentTitle").commit();
        }
    }

    private void assertCatalogSearchBack(Activity app, Object catalog, Method render) throws Exception {
        Field search = field(app, "catalogSearchField");
        Method openSearch = app.getClass().getDeclaredMethod("openCatalogSearch", boolean.class);
        openSearch.setAccessible(true);
        ScrollView scroll = onMain(() -> {
            render.invoke(app, catalog);
            openSearch.invoke(app, false);
            ((EditText) search.get(app)).setText("Spec ");
            return (ScrollView) field(app, "screenScroll").get(app);
        });
        waitForIdleSync();
        // Keep the synthetic selection's files request queued until Back has abandoned it.
        CountDownLatch release = new CountDownLatch(1);
        ExecutorService worker = (ExecutorService) field(app, "network").get(app);
        worker.submit(() -> { release.await(); return null; });
        try {
            int expected = onMain(() -> {
                scroll.scrollTo(0, scroll.getHeight() / 2);
                int position = scroll.getScrollY();
                if (position <= 0) throw new IllegalStateException("Expected a scrolled search result.");
                namedView(app, "Spec 7", true).performClick();
                namedView(app, "Back to specifications", true);
                app.onBackPressed();
                render.invoke(app, catalog);
                return position;
            });
            waitForIdleSync();
            onMain(() -> {
                EditText query = (EditText) search.get(app);
                if (query == null || !"Spec ".contentEquals(query.getText()) || scroll.getScrollY() != expected) {
                    throw new IllegalStateException("Back lost the specification search or its scroll position.");
                }
                return null;
            });
        } finally {
            release.countDown();
        }
    }

    private static View catalogPart(Object group, String part) throws ReflectiveOperationException {
        Method accessor = group.getClass().getDeclaredMethod(part);
        accessor.setAccessible(true);
        return (View) accessor.invoke(group);
    }

    private static void assertCatalogRows(Object group, String... expected) throws ReflectiveOperationException {
        LinearLayout rows = (LinearLayout) catalogPart(group, "rows");
        if (rows.getChildCount() != expected.length) {
            throw new IllegalStateException("Expected " + expected.length + " specification rows, found "
                    + rows.getChildCount());
        }
        for (int index = 0; index < expected.length; index++) {
            View row = rows.getChildAt(index);
            if (row.getVisibility() != View.VISIBLE || !expected[index].contentEquals(row.getContentDescription())) {
                throw new IllegalStateException("Expected visible specification " + expected[index]);
            }
        }
    }

    /** Drives the production resolved-service filter with a routed peer, then the phone itself. */
    private void assertWifiResolvedPeerFiltering(Activity app) throws Exception {
        ConnectivityManager connectivity = app.getSystemService(ConnectivityManager.class);
        Network network = connectivity.getActiveNetwork();
        LinkProperties properties = connectivity.getLinkProperties(network);
        if (properties == null) throw new IllegalStateException("The emulator has no Wi-Fi routes.");
        InetAddress peer = properties.getRoutes().stream()
                .filter(route -> route.isDefaultRoute()
                        && route.getGateway() instanceof Inet4Address)
                .map(route -> route.getGateway()).findFirst().orElseThrow();
        InetAddress local = properties.getLinkAddresses().stream()
                .map(link -> link.getAddress())
                .filter(address -> address instanceof Inet4Address)
                .findFirst().orElseThrow();
        Method showNearby = app.getClass().getDeclaredMethod("showNearby");
        showNearby.setAccessible(true);
        Class<?> browserType = app.getClassLoader().loadClass("app.peerspec.phone.NearbyComputers");
        Method publish = browserType.getDeclaredMethod("publish", NsdServiceInfo.class, String.class);
        publish.setAccessible(true);
        Field browser = field(app, "discovery");
        Field rows = field(app, "nearbyRows");
        runOnMainSync(() -> {
            try {
                showNearby.invoke(app);
                Object active = browser.get(app);
                if (active == null) throw new IllegalStateException("Wi-Fi discovery did not start.");
                publish.invoke(active, resolvedFixture(network, peer), "Routed peer");
                if (((java.util.Map<?, ?>) rows.get(app)).size() != 1) {
                    throw new IllegalStateException("A routed Wi-Fi peer was not offered.");
                }
                publish.invoke(active, resolvedFixture(network, local), "Phone itself");
                if (((java.util.Map<?, ?>) rows.get(app)).size() != 1) {
                    throw new IllegalStateException("Discovery offered the phone's own address.");
                }
            } catch (ReflectiveOperationException error) {
                throw new IllegalStateException(error);
            } finally {
                try { showNearby.invoke(app); }
                catch (ReflectiveOperationException error) { throw new IllegalStateException(error); }
            }
        });
    }

    private static NsdServiceInfo resolvedFixture(Network network, InetAddress address) {
        NsdServiceInfo info = new NsdServiceInfo();
        info.setNetwork(network);
        info.setServiceType("_peerspec-pc._tcp");
        info.setPort(37841);
        info.setHostAddresses(java.util.List.of(address));
        info.setAttribute("v", "1");
        info.setAttribute("pin", "ab".repeat(32));
        return info;
    }

    /** Simulates two accepted NSD callbacks without relying on an emulator tethering interface. */
    private void assertNearbyResultOwnership(Activity app) throws Exception {
        assertNearbyResultOwnership(app, false);
    }

    private void assertNearbyResultOwnership(Activity app, boolean preview) throws Exception {
        ClassLoader loader = app.getClassLoader();
        Class<?> activity = app.getClass();
        Class<?> endpointType = loader.loadClass("app.peerspec.phone.PhoneClient$SavedConnection");
        Class<?> observerType = loader.loadClass("app.peerspec.phone.NearbyComputers$Observer");
        Class<?> browserType = loader.loadClass("app.peerspec.phone.NearbyComputers");
        Class<?> linksType = loader.loadClass("app.peerspec.phone.HotspotLinks");
        Constructor<?> endpoint = endpointType.getDeclaredConstructor(String.class, int.class, String.class);
        Constructor<?> browser = browserType.getDeclaredConstructor(Context.class, linksType,
                android.os.Handler.class, observerType);
        endpoint.setAccessible(true);
        browser.setAccessible(true);
        Object wifiPc = endpoint.newInstance("192.168.56.10", 37841, "ab".repeat(32));
        Object hotspotPc = endpoint.newInstance("192.168.43.10", 37841, "cd".repeat(32));
        Field wifiBrowser = field(app, "discovery");
        Field hotspotBrowser = field(app, "hotspotDiscovery");
        Field wifiRevision = field(app, "wifiSearchRevision");
        Field hotspotRevision = field(app, "hotspotSearchRevision");
        Field rows = field(app, "nearbyRows");
        Method makeObserver = activity.getDeclaredMethod("nearbyObserver", boolean.class, long.class);
        Method found = observerType.getDeclaredMethod("found", String.class, endpointType);
        Method lost = observerType.getDeclaredMethod("lost", String.class);
        Method showNearby = activity.getDeclaredMethod("showNearby");
        for (Method method : new Method[]{makeObserver, found, lost, showNearby}) method.setAccessible(true);
        runOnMainSync(() -> {
            try {
                showNearby.invoke(app);
                if (wifiBrowser.get(app) == null) {
                    throw new IllegalStateException("The emulator did not start ordinary Wi-Fi discovery.");
                }
                Object wifiObserver = makeObserver.invoke(app, false, wifiRevision.getLong(app));
                long hotspotRun = hotspotRevision.getLong(app) + 1;
                hotspotRevision.setLong(app, hotspotRun);
                Object hotspotObserver = makeObserver.invoke(app, true, hotspotRun);
                hotspotBrowser.set(app, browser.newInstance(app, field(app, "hotspotLinks").get(app),
                        new android.os.Handler(app.getMainLooper()), hotspotObserver));
                found.invoke(wifiObserver, "Same computer", wifiPc);
                found.invoke(hotspotObserver, "Same computer", hotspotPc);
                if (((java.util.Map<?, ?>) rows.get(app)).size() != 2) {
                    throw new IllegalStateException("Same-name computers did not coexist across links.");
                }
                java.util.Set<String> labels = new java.util.HashSet<>();
                for (Object row : ((java.util.Map<?, ?>) rows.get(app)).values()) {
                    labels.add(((View) row).getContentDescription().toString());
                }
                if (!labels.contains("Same computer · Wi-Fi")
                        || !labels.contains("Same computer · Hotspot")) {
                    throw new IllegalStateException("Same-name computers were not identified by route.");
                }
                if (preview) return;
                lost.invoke(wifiObserver, "Same computer");
                if (((java.util.Map<?, ?>) rows.get(app)).size() != 1) {
                    throw new IllegalStateException("Wi-Fi loss removed the hotspot computer.");
                }
                View remaining = (View) ((java.util.Map<?, ?>) rows.get(app)).values().iterator().next();
                if (!"Same computer".contentEquals(remaining.getContentDescription())) {
                    throw new IllegalStateException("The unique computer kept an unnecessary route label.");
                }
                wifiRevision.setLong(app, wifiRevision.getLong(app) + 1);
                found.invoke(wifiObserver, "Late computer", wifiPc);
                if (((java.util.Map<?, ?>) rows.get(app)).size() != 1) {
                    throw new IllegalStateException("A stale callback added a computer.");
                }
                Object otherRoute = endpoint.newInstance("192.168.43.11", 37841, "cd".repeat(32));
                found.invoke(hotspotObserver, "Same computer", otherRoute);
                if (((java.util.Map<?, ?>) rows.get(app)).size() != 1) {
                    throw new IllegalStateException("Another route duplicated the same computer.");
                }
                Object otherPc = endpoint.newInstance("192.168.43.12", 37841, "ef".repeat(32));
                found.invoke(hotspotObserver, "Same computer", otherPc);
                labels.clear();
                for (Object row : ((java.util.Map<?, ?>) rows.get(app)).values()) {
                    String title = ((View) row).getContentDescription().toString();
                    if (!title.startsWith("Same computer") || title.contains("192.168.")) {
                        throw new IllegalStateException("A same-name device was labeled with its address.");
                    }
                    labels.add(title);
                }
                if (labels.size() != 2) throw new IllegalStateException("Same-name devices need different labels.");
            } catch (ReflectiveOperationException error) {
                throw new IllegalStateException(error);
            } finally {
                if (!preview) {
                    try { showNearby.invoke(app); }
                    catch (ReflectiveOperationException error) { throw new IllegalStateException(error); }
                }
            }
        });
    }

    /** Returning from the scanner can precede the first usable route callback. */
    private void assertScannedRouteRecoveryAndRetry(Activity app) throws Exception {
        ConnectivityManager connectivity = app.getSystemService(ConnectivityManager.class);
        Network network = connectivity.getActiveNetwork();
        LinkProperties properties = connectivity.getLinkProperties(network);
        if (properties == null) throw new IllegalStateException("The emulator has no Wi-Fi routes.");
        InetAddress peer = properties.getRoutes().stream()
                .filter(route -> route.isDefaultRoute()
                        && route.getGateway() instanceof Inet4Address)
                .map(route -> route.getGateway()).findFirst().orElseThrow();
        InetAddress local = properties.getLinkAddresses().stream()
                .map(link -> link.getAddress())
                .filter(address -> address instanceof Inet4Address)
                .findFirst().orElseThrow();
        Class<?> activity = app.getClass();
        Class<?> linkType = app.getClassLoader().loadClass("app.peerspec.phone.WifiLink");
        Constructor<?> link = linkType.getDeclaredConstructor(Network.class, String.class, java.util.Set.class);
        link.setAccessible(true);
        Object ready = link.newInstance(network, local.getHostAddress(), java.util.Set.of());
        Field wifi = field(app, "currentWifiLink");
        Field pending = field(app, "pendingScannedComputer");
        Field timeout = field(app, "scannedRouteTimeout");
        Method showNearby = activity.getDeclaredMethod("showNearby");
        Method onResult = activity.getDeclaredMethod("onActivityResult", int.class, int.class, Intent.class);
        Method resume = activity.getDeclaredMethod("resumeScannedPairing");
        for (Method method : new Method[]{showNearby, onResult, resume}) method.setAccessible(true);
        int titleId = app.getResources().getIdentifier("pairing_title", "id", app.getPackageName());
        int instructionId = app.getResources().getIdentifier("pairing_instruction", "id", app.getPackageName());
        int actionsId = app.getResources().getIdentifier("pairing_retry_actions", "id", app.getPackageName());
        int retryId = app.getResources().getIdentifier("pairing_retry", "id", app.getPackageName());
        if (titleId == 0 || instructionId == 0 || actionsId == 0 || retryId == 0) {
            throw new IllegalStateException("The pairing fixture cannot find its controls.");
        }
        Object[] candidate = new Object[1];
        runOnMainSync(() -> {
            try {
                showNearby.invoke(app);
                wifi.set(app, null);
                String qr = "peerspec://nearby?host=" + peer.getHostAddress()
                        + "&port=37841&pin=" + "cd".repeat(32);
                onResult.invoke(app, 41, Activity.RESULT_OK,
                        new Intent().putExtra("app.peerspec.phone.NEARBY_QR", qr));
                candidate[0] = pending.get(app);
                if (candidate[0] == null || timeout.get(app) == null
                        || !"Scanned computer".contentEquals(
                                ((TextView) app.findViewById(titleId)).getText())
                        || !"Checking the local connection…".contentEquals(
                                ((TextView) app.findViewById(instructionId)).getText())) {
                    throw new IllegalStateException("A scanned PC was not held until the route appeared.");
                }
                wifi.set(app, ready);
                resume.invoke(app);
                if (pending.get(app) != null || timeout.get(app) != null
                        || !"Connecting to your PC…".contentEquals(
                                ((TextView) app.findViewById(instructionId)).getText())) {
                    throw new IllegalStateException("The pending scan did not continue on the new Wi-Fi route.");
                }
            } catch (ReflectiveOperationException error) {
                throw new IllegalStateException(error);
            }
        });
        long deadline = SystemClock.elapsedRealtime() + 15_000L;
        AtomicBoolean failed = new AtomicBoolean();
        while (SystemClock.elapsedRealtime() < deadline && !failed.get()) {
            runOnMainSync(() -> {
                View actions = app.findViewById(actionsId);
                failed.set(actions != null && actions.isShown() && app.findViewById(retryId).isEnabled());
            });
            if (!failed.get()) SystemClock.sleep(100L);
        }
        if (!failed.get()) throw new IllegalStateException("A failed connection kept the connecting prompt.");
        runOnMainSync(() -> {
            try {
                wifi.set(app, null);
                View retry = app.findViewById(retryId);
                if (retry == null || !retry.performClick() || pending.get(app) != candidate[0]
                        || timeout.get(app) == null) {
                    throw new IllegalStateException("Retry did not keep the scanned PC candidate.");
                }
                showNearby.invoke(app);
            } catch (ReflectiveOperationException error) {
                throw new IllegalStateException(error);
            }
        });
    }

    private void assertQueuedRequestAbandoned(Activity app) throws Exception {
        Field network = app.getClass().getDeclaredField("network");
        network.setAccessible(true);
        ExecutorService executor = (ExecutorService) network.get(app);
        CountDownLatch started = new CountDownLatch(1);
        CountDownLatch release = new CountDownLatch(1);
        Future<?> blocker = executor.submit(() -> {
            started.countDown();
            if (!release.await(10, TimeUnit.SECONDS)) {
                throw new IllegalStateException("The queued request blocker timed out.");
            }
            return null;
        });
        try {
            if (!started.await(5, TimeUnit.SECONDS)) {
                throw new IllegalStateException("The request worker did not start.");
            }
            AtomicInteger executed = new AtomicInteger();
            AtomicInteger completed = new AtomicInteger();
            Callable<JSONObject> request = () -> {
                executed.incrementAndGet();
                return new JSONObject().put("ok", true);
            };
            Method runRequest = app.getClass().getDeclaredMethod(
                    "runRequest", Callable.class, Consumer.class, Runnable.class);
            runRequest.setAccessible(true);
            Method showHome = app.getClass().getDeclaredMethod("showHome");
            showHome.setAccessible(true);
            runOnMainSync(() -> {
                try {
                    runRequest.invoke(app, request, (Consumer<JSONObject>) response -> completed.incrementAndGet(), null);
                    showHome.invoke(app);
                } catch (ReflectiveOperationException error) {
                    throw new IllegalStateException(error);
                }
            });
            // Keep every fixture read in the worker queue until its screen has been abandoned.
            assertReconnectBudget(app, showHome);
            release.countDown();
            blocker.get(5, TimeUnit.SECONDS);
            executor.submit(() -> {}).get(5, TimeUnit.SECONDS);
            waitForIdleSync();
            if (executed.get() != 0 || completed.get() != 0) {
                throw new IllegalStateException("A request ran after navigation changed its screen.");
            }
        } finally {
            release.countDown();
        }
    }

    private void assertReconnectBudget(Activity app, Method showHome) throws Exception {
        Class<?> endpointType = app.getClassLoader().loadClass("app.peerspec.phone.PhoneClient$SavedConnection");
        Constructor<?> endpointConstructor = endpointType.getDeclaredConstructor(String.class, int.class, String.class);
        endpointConstructor.setAccessible(true);
        Object endpoint = endpointConstructor.newInstance("192.168.56.1", 37841, "ab".repeat(32));
        Field saved = app.getClass().getDeclaredField("saved");
        Field page = app.getClass().getDeclaredField("page");
        Field polling = app.getClass().getDeclaredField("pollingActive");
        Field attempts = app.getClass().getDeclaredField("reconnectAttempt");
        Field pending = app.getClass().getDeclaredField("reconnectCheck");
        Field wifi = app.getClass().getDeclaredField("currentWifiLink");
        for (Field field : new Field[]{saved, page, polling, attempts, pending, wifi}) field.setAccessible(true);
        Constructor<?> link = wifi.getType().getDeclaredConstructor(Network.class, String.class, java.util.Set.class);
        link.setAccessible(true);
        Network network = app.getSystemService(ConnectivityManager.class).getActiveNetwork();
        Object ready = link.newInstance(network, "192.168.56.20", java.util.Collections.emptySet());
        android.os.Handler handler = new android.os.Handler(app.getMainLooper());
        Method schedule = app.getClass().getDeclaredMethod("scheduleReconnect");
        Method redraw = app.getClass().getDeclaredMethod("clearScreen");
        schedule.setAccessible(true);
        redraw.setAccessible(true);
        Object catalog = Arrays.stream(page.getType().getEnumConstants())
                .filter(value -> "CATALOG".equals(value.toString()))
                .findFirst().orElseThrow();
        onMain(() -> {
            Object originalSaved = saved.get(app);
            Object originalWifi = wifi.get(app);
            int originalAttempts = attempts.getInt(app);
            try {
                saved.set(app, endpoint);
                page.set(app, catalog);
                if (!polling.getBoolean(app)) throw new IllegalStateException("The fixture activity is not foregrounded.");
                wifi.set(app, null);
                schedule.invoke(app);
                if (attempts.getInt(app) != 0 || pending.get(app) != null) {
                    throw new IllegalStateException("An offline screen spent its reconnect budget or started a timer.");
                }
                wifi.set(app, ready);
                schedule.invoke(app);
                redraw.invoke(app);
                if (attempts.getInt(app) != 0 || pending.get(app) != null) {
                    throw new IllegalStateException("Cancelling a timer spent an attempt before dispatch.");
                }
                for (int count = 1; count <= 6; count++) {
                    schedule.invoke(app);
                    Runnable timer = (Runnable) pending.get(app);
                    if (attempts.getInt(app) != count - 1 || timer == null) {
                        throw new IllegalStateException("A retry was charged before dispatch.");
                    }
                    handler.removeCallbacks(timer);
                    timer.run();
                    redraw.invoke(app);
                    if (attempts.getInt(app) != count || pending.get(app) != null) {
                        throw new IllegalStateException("A screen redraw lost the dispatched attempt count.");
                    }
                }
                schedule.invoke(app);
                if (attempts.getInt(app) != 6 || pending.get(app) != null) {
                    throw new IllegalStateException("Reconnect exceeded its six-attempt limit.");
                }
            } finally {
                saved.set(app, originalSaved);
                wifi.set(app, originalWifi);
                attempts.setInt(app, originalAttempts);
                showHome.invoke(app);
            }
            return null;
        });
    }

    private String requiredArgument(String name) {
        String value = args.getString(name);
        if (value == null || value.isEmpty()) throw new IllegalArgumentException("Missing " + name);
        return value;
    }

    /** A real Android NSD record must resolve to this phone before testing its rejection. */
    private boolean verifySelfAdvertisementRejected(Activity app) throws Exception {
        ConnectivityManager connectivity = app.getSystemService(ConnectivityManager.class);
        Network network = connectivity.getActiveNetwork();
        NetworkCapabilities caps = connectivity.getNetworkCapabilities(network);
        if (caps == null || !caps.hasTransport(NetworkCapabilities.TRANSPORT_WIFI)
                || !caps.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_VPN)) {
            throw new IllegalStateException("The emulator needs a virtual Wi-Fi network.");
        }
        Method showNearby = app.getClass().getDeclaredMethod("showNearby");
        showNearby.setAccessible(true);
        Field browser = field(app, "discovery");
        runOnMainSync(() -> {
            try { showNearby.invoke(app); }
            catch (ReflectiveOperationException error) { throw new IllegalStateException(error); }
        });
        if (browser.get(app) == null) throw new IllegalStateException("Wi-Fi discovery did not start.");
        NsdServiceInfo info = new NsdServiceInfo();
        info.setNetwork(network);
        info.setServiceType("_peerspec-pc._tcp");
        info.setServiceName(ROW);
        info.setPort(37841);
        info.setAttribute("v", "1");
        info.setAttribute("pin", "00".repeat(32));
        NsdManager manager = app.getSystemService(NsdManager.class);
        CountDownLatch registered = new CountDownLatch(1);
        CountDownLatch unregistered = new CountDownLatch(1);
        AtomicBoolean accepted = new AtomicBoolean();
        NsdManager.RegistrationListener listener = new NsdManager.RegistrationListener() {
            public void onServiceRegistered(NsdServiceInfo info) {
                accepted.set(ROW.equals(info.getServiceName()));
                registered.countDown();
            }
            public void onRegistrationFailed(NsdServiceInfo info, int reason) { registered.countDown(); }
            public void onServiceUnregistered(NsdServiceInfo info) { unregistered.countDown(); }
            public void onUnregistrationFailed(NsdServiceInfo info, int reason) { unregistered.countDown(); }
        };
        manager.registerService(info, NsdManager.PROTOCOL_DNS_SD, listener);
        try {
            if (!registered.await(6, TimeUnit.SECONDS) || !accepted.get()) return false;
            CountDownLatch discovered = new CountDownLatch(1);
            AtomicReference<NsdServiceInfo> found = new AtomicReference<>();
            NsdManager.DiscoveryListener monitor = new NsdManager.DiscoveryListener() {
                public void onDiscoveryStarted(String type) { }
                public void onServiceFound(NsdServiceInfo service) {
                    if (ROW.equals(service.getServiceName())) {
                        found.set(service);
                        discovered.countDown();
                    }
                }
                public void onServiceLost(NsdServiceInfo service) { }
                public void onDiscoveryStopped(String type) { }
                public void onStartDiscoveryFailed(String type, int reason) { discovered.countDown(); }
                public void onStopDiscoveryFailed(String type, int reason) { }
            };
            manager.discoverServices("_peerspec-pc._tcp", NsdManager.PROTOCOL_DNS_SD,
                    network, Runnable::run, monitor);
            try {
                if (!discovered.await(10, TimeUnit.SECONDS) || found.get() == null) return false;
                CountDownLatch resolved = new CountDownLatch(1);
                AtomicReference<NsdServiceInfo> answer = new AtomicReference<>();
                manager.resolveService(found.get(), new NsdManager.ResolveListener() {
                    public void onServiceResolved(NsdServiceInfo service) {
                        answer.set(service);
                        resolved.countDown();
                    }
                    public void onResolveFailed(NsdServiceInfo service, int reason) { resolved.countDown(); }
                });
                if (!resolved.await(10, TimeUnit.SECONDS) || answer.get() == null) return false;
                NsdServiceInfo resolvedSelf = answer.get();
                if (resolvedSelf.getPort() != 37841
                        || (resolvedSelf.getNetwork() != null && !network.equals(resolvedSelf.getNetwork()))
                        || !Arrays.equals(resolvedSelf.getAttributes().get("v"), new byte[]{'1'})
                        || !Arrays.equals(resolvedSelf.getAttributes().get("pin"),
                                "00".repeat(32).getBytes(java.nio.charset.StandardCharsets.US_ASCII))) {
                    return false;
                }
                LinkProperties links = connectivity.getLinkProperties(network);
                if (links == null) return false;
                java.util.List<InetAddress> addresses = resolvedSelf.getHostAddresses();
                if (addresses == null || addresses.isEmpty()) {
                    if (resolvedSelf.getHost() == null) return false;
                    addresses = java.util.List.of(resolvedSelf.getHost());
                }
                boolean ownAddress = addresses.stream().anyMatch(address -> address instanceof Inet4Address
                        && links.getLinkAddresses()
                        .stream().anyMatch(local -> local.getAddress().equals(address)));
                if (!ownAddress) return false;
                Class<?> browserType = app.getClassLoader().loadClass("app.peerspec.phone.NearbyComputers");
                Method publish = browserType.getDeclaredMethod("publish", NsdServiceInfo.class, String.class);
                publish.setAccessible(true);
                runOnMainSync(() -> {
                    try { publish.invoke(browser.get(app), resolvedSelf, ROW); }
                    catch (ReflectiveOperationException error) { throw new IllegalStateException(error); }
                });
                // The positive NSD discovery and resolution above distinguish rejection from
                // a timeout that merely found no service.
                long end = SystemClock.elapsedRealtime() + 1_000L;
                while (SystemClock.elapsedRealtime() < end) {
                    AtomicBoolean row = new AtomicBoolean();
                    runOnMainSync(() -> row.set(containsRow(app.getWindow().getDecorView())));
                    if (row.get()) throw new IllegalStateException("The phone offered its own NSD service.");
                    SystemClock.sleep(100L);
                }
                return true;
            } finally {
                try { manager.stopServiceDiscovery(monitor); }
                catch (IllegalArgumentException alreadyStopped) { }
            }
        } finally {
            // unregister even on timeout so registration cannot outlive this step.
            try {
                manager.unregisterService(listener);
                unregistered.await(3, TimeUnit.SECONDS);
            } catch (IllegalArgumentException gone) {
                if (accepted.get()) throw gone;
            }
        }
    }

    private static boolean containsRow(View view) {
        if (view.getContentDescription() != null
                && (ROW.contentEquals(view.getContentDescription())
                        || view.getContentDescription().toString().startsWith(ROW + " · "))
                && view.isClickable() && view.isShown()) return true;
        if (view instanceof ViewGroup children) {
            for (int i = 0; i < children.getChildCount(); i++) {
                if (containsRow(children.getChildAt(i))) return true;
            }
        }
        return false;
    }

    private void enterRealPairing(Activity app) throws Exception {
        String host = args.getString("host", "");
        String pin = args.getString("pin", "");
        // Matches the repository's isolated VirtualBox E2E adapter. The fixture has no service socket.
        if (!"192.168.56.1".equals(host) || !pin.matches("[0-9a-f]{64}")) {
            throw new IllegalArgumentException("Supply the isolated host-only IPv4 address and public key pin.");
        }
        Class<?> type = app.getClassLoader().loadClass("app.peerspec.phone.PhoneClient$SavedConnection");
        Constructor<?> constructor = type.getDeclaredConstructor(String.class, int.class, String.class);
        constructor.setAccessible(true);
        Object endpoint = constructor.newInstance(host, 37841, pin);
        Method begin = app.getClass().getDeclaredMethod("beginNearbyPair", String.class, type);
        begin.setAccessible(true);
        runOnMainSync(() -> {
            try { begin.invoke(app, "Isolated test PC", endpoint); }
            catch (ReflectiveOperationException error) { throw new IllegalStateException(error); }
        });
    }
}
