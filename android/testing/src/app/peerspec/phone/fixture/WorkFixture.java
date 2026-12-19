package app.peerspec.phone.fixture;

import android.app.Activity;
import android.app.Dialog;
import android.graphics.Bitmap;
import android.os.Bundle;
import android.os.SystemClock;
import android.text.Spanned;
import android.text.style.ForegroundColorSpan;
import android.view.KeyEvent;
import android.view.View;
import android.view.accessibility.AccessibilityNodeInfo;
import android.widget.LinearLayout;
import android.widget.TextView;

import org.json.JSONArray;
import org.json.JSONObject;

import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.lang.reflect.Method;
import java.util.ArrayList;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.ThreadPoolExecutor;

import static app.peerspec.phone.fixture.NearbyRunner.field;

/** Drives real activity and dialog controls with synthetic PC replies. No request reaches a socket. */
final class WorkFixture {
    private static final String TITLE = "Guest checkout";
    private static final String PATH = "requirements.md";
    private final NearbyRunner runner;
    private final Activity app;
    private final ThreadPoolExecutor network;

    WorkFixture(NearbyRunner runner, Activity app) throws Exception {
        this.runner = runner;
        this.app = app;
        network = (ThreadPoolExecutor) field(app, "network").get(app);
    }

    void run(boolean screenshots) throws Exception {
        CountDownLatch release = new CountDownLatch(1);
        network.submit(() -> { release.await(); return null; });
        String phase = "Active work";
        try {
            openWork();
            if (screenshots) capture("active-work");
            phase = "Open discussion";
            openThread();
            phase = "Review changes";
            review(screenshots);
            phase = "Stop confirmation";
            checkStop();
            phase = "Back navigation";
            runner.onMain(() -> {
                app.onBackPressed();
                require("THREAD".equals(field(app, "page").get(app).toString()));
                method("submissionFinished").invoke(app);
                app.onBackPressed();
                require("WORK".equals(field(app, "page").get(app).toString()));
                app.onBackPressed();
                require("CATALOG".equals(field(app, "page").get(app).toString()));
                method("cancelPolling").invoke(app);
                return null;
            });
        } catch (Exception failure) {
            Bundle status = new Bundle();
            status.putString("work_assertion", phase);
            runner.sendStatus(0, status);
            throw failure;
        } finally {
            network.getQueue().clear();
            release.countDown();
        }
    }

    private void openWork() throws Exception {
        JSONObject catalog = new JSONObject().put("projects", new JSONArray())
                .put("standalone_specifications", new JSONArray().put(
                        new JSONObject().put("id", "shop").put("title", "Checkout flow")));
        JSONArray rows = new JSONArray()
                .put(item("shop", "Checkout flow", TITLE, "running", "Codex"))
                .put(item("library", "Saved searches", "Choose the default sort order", "waiting_for_answer", "Claude Code"))
                .put(item("sync", "Offline mode", "Verify the migration", "waiting_for_approval", "Codex"))
                .put(item("alerts", "Delivery updates", "Refine notification timing", "applying", "Claude Code")
                        .put("question_run_id", "earlier-run"))
                .put(item("orders", "Order history", "Review return windows", "queued", "Codex"));
        Class<?> work = field(app, "activeWork").getType();
        Method read = work.getDeclaredMethod("read", JSONObject.class);
        read.setAccessible(true);
        Object snapshot = read.invoke(null, new JSONObject().put("items", rows).put("truncated", false));
        runner.onMain(() -> {
            var saved = field(app, "saved");
            var endpoint = saved.getType().getDeclaredConstructor(String.class, int.class, String.class);
            endpoint.setAccessible(true);
            saved.set(app, endpoint.newInstance("192.168.56.1", 37841, "ab".repeat(32)));
            method("showCatalog", JSONObject.class).invoke(app, catalog);
            require(((View) field(app, "workEntry").get(app)).performClick());
            method("renderWork", work).invoke(app, snapshot);
            method("setStatus", String.class).invoke(app, "Connected");
            View screen = (View) field(app, "screen").get(app);
            find(screen, "Question for you");
            find(screen, "Question from an earlier run · Applying changes…");
            find(screen, "Review your agent’s request on your PC");
            find(screen, "Working…");
            return null;
        });
        runner.waitForIdleSync();
    }

    private static JSONObject item(String id, String spec, String title, String phase, String provider) throws Exception {
        return new JSONObject().put("spec", id).put("spec_title", spec).put("id", id + "-discussion")
                .put("title", title).put("phase", phase).put("provider", provider)
                .put("run_id", id + "-run")
                .put("question_run_id", phase.equals("waiting_for_answer") ? id + "-run" : JSONObject.NULL)
                .put("stop_requested", false);
    }

    private void openThread() throws Exception {
        runner.onMain(() -> {
            click((View) field(app, "screen").get(app), TITLE);
            require("shop".equals(field(app, "currentSpecification").get(app)));
            require("shop-discussion".equals(field(app, "currentDiscussion").get(app)));
            method("renderComposer", String.class, String.class).invoke(app, "shop", "shop-discussion");
            field(app, "stoppableRun").set(app, "run-1");
            Method render = method("renderPendingQuestion", JSONObject.class);
            render.invoke(app, new JSONObject().put("run_id", "run-0").put("request_id", "previous")
                    .put("revision", 1).put("questions", new JSONArray().put(
                            new JSONObject().put("id", "method").put("question", "Which payment methods?"))));
            method("updateThreadState", String.class, JSONObject.class).invoke(app, "working",
                    new JSONObject().put("phase", "running").put("provider", "Codex"));
            TextView state = (TextView) field(app, "threadStateView").get(app);
            require(state.getVisibility() == View.VISIBLE && "Working… · Codex".contentEquals(state.getText()));
            render.invoke(app, (Object) null);
            return null;
        });
        runner.waitForIdleSync();
    }

    private void review(boolean screenshots) throws Exception {
        String diff = "@@ -8 +8 @@\n ## Payment\n-Require sign-in before payment.\n"
                + "+Allow shoppers to pay as guests.\n+Keep the cart when a card is declined.\n"
                + " \n ## Confirmation\n-Show a registration form.\n+Email the receipt and offer to create an account.\n";
        runner.onMain(() -> {
            method("showChanges").invoke(app);
            LinearLayout list = reviewBody("changesDialog");
            JSONObject change = new JSONObject().put("ordinal", 3).put("status", "Applied")
                    .put("change_id", "checkout-3").put("files", new JSONArray().put(PATH).put("tasks.md"));
            method("renderChanges", LinearLayout.class, JSONObject.class).invoke(app, list,
                    new JSONObject().put("changes", new JSONArray().put(change)).put("truncated", false));
            find(list, "Change 3");
            click(list, PATH);
            LinearLayout body = reviewBody("diffDialog");
            method("renderDiff", LinearLayout.class, String.class, JSONObject.class).invoke(app, body, PATH,
                    new JSONObject().put("path", PATH).put("kind", "modified").put("diff", diff));
            TextView lines = (TextView) find(body, "Allow shoppers");
            require(lines.isTextSelectable() && diff.contentEquals(lines.getText())
                    && lines.getText() instanceof Spanned styled
                    && styled.getSpans(0, styled.length(), ForegroundColorSpan.class).length == 6);
            return null;
        });
        runner.waitForIdleSync();
        if (screenshots) capture("file-changes");
        runner.sendKeyDownUpSync(KeyEvent.KEYCODE_BACK);
        runner.waitForIdleSync();
        runner.onMain(() -> {
            require(((Dialog) field(app, "changesDialog").get(app)).isShowing());
            require(field(app, "diffDialog").get(app) == null);
            return null;
        });
        runner.sendKeyDownUpSync(KeyEvent.KEYCODE_BACK);
        runner.waitForIdleSync();
    }

    private LinearLayout reviewBody(String dialog) throws Exception {
        Dialog window = (Dialog) field(app, dialog).get(app);
        LinearLayout body = (LinearLayout) find(window.getWindow().getDecorView(), "Loading changes").getParent();
        body.removeAllViews();
        return body;
    }

    private void checkStop() throws Exception {
        int queued = network.getQueue().size();
        for (String target : new String[]{"cancel", "stale", "current"}) {
            runner.onMain(() -> {
                method("confirmStop", String.class).invoke(app, field(app, "stoppableRun").get(app));
                if (target.equals("stale")) field(app, "stoppableRun").set(app, "run-2");
                return null;
            });
            confirm(target.equals("cancel") ? "Keep running" : "Stop agent");
            boolean stop = target.equals("current");
            runner.onMain(() -> {
                Object requested = field(app, "stoppingRun").get(app);
                require(stop ? "run-2".equals(requested) : requested == null);
                require(network.getQueue().size() == queued + (stop ? 1 : 0));
                return null;
            });
        }
    }

    private void confirm(String label) {
        long deadline = SystemClock.elapsedRealtime() + 5_000;
        do {
            runner.waitForIdleSync();
            var root = runner.getUiAutomation().getRootInActiveWindow();
            if (root != null && !root.findAccessibilityNodeInfosByText("Stop this agent turn?").isEmpty()) {
                for (var node : root.findAccessibilityNodeInfosByText(label)) {
                    if (node.isClickable() && node.performAction(AccessibilityNodeInfo.ACTION_CLICK)) {
                        runner.waitForIdleSync();
                        return;
                    }
                }
            }
            SystemClock.sleep(40);
        } while (SystemClock.elapsedRealtime() < deadline);
        throw new IllegalStateException("Missing Stop action");
    }

    private void capture(String name) throws Exception {
        runner.getUiAutomation().waitForIdle(250, 4000);
        Bitmap screenshot = runner.getUiAutomation().takeScreenshot();
        try (var out = new FileOutputStream(new File(app.getExternalCacheDir(), name + ".png"))) {
            if (!screenshot.compress(Bitmap.CompressFormat.PNG, 100, out)) throw new IOException("Screenshot failed");
        } finally { screenshot.recycle(); }
    }

    private Method method(String name, Class<?>... args) throws Exception {
        Method method = app.getClass().getDeclaredMethod(name, args);
        method.setAccessible(true);
        return method;
    }

    private static View find(View root, String label) {
        var candidates = new ArrayList<View>();
        root.findViewsWithText(candidates, label, View.FIND_VIEWS_WITH_TEXT);
        if (candidates.isEmpty()) throw new IllegalStateException("Missing work item");
        return candidates.get(0);
    }

    private static void click(View root, String label) {
        View target = find(root, label);
        while (!target.isClickable() && target.getParent() instanceof View parent) target = parent;
        require(target.performClick());
    }

    private static void require(boolean condition) {
        if (!condition) throw new IllegalStateException("Unexpected work state");
    }
}
