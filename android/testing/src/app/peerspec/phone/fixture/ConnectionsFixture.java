package app.peerspec.phone.fixture;

import android.app.Activity;
import android.app.Dialog;
import android.content.Context;
import android.content.ContextWrapper;
import android.content.SharedPreferences;
import android.graphics.Bitmap;
import android.os.SystemClock;
import android.view.View;
import android.view.ViewGroup;
import android.view.accessibility.AccessibilityNodeInfo;
import android.widget.Switch;
import android.widget.TextView;

import org.json.JSONArray;
import org.json.JSONObject;

import java.io.FileOutputStream;
import java.lang.reflect.Constructor;
import java.lang.reflect.Method;
import java.util.ArrayList;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.ThreadPoolExecutor;
import java.util.concurrent.TimeUnit;
import java.util.regex.Pattern;

/** Exercises the real saved-device UI with a private fixture pairing store and no PC traffic. */
final class ConnectionsFixture {
    private static final String PREFS = "connections-fixture";
    private static final String NAME = "Studio laptop";
    private static final Pattern ADDRESS = Pattern.compile("\\b(?:[0-9]{1,3}\\.){3}[0-9]{1,3}\\b");
    private final NearbyRunner runner;
    private final Activity app;
    private final Class<?> endpointType;
    private final Constructor<?> endpoint;
    private final Constructor<?> clientConstructor;
    private final Context fixtureContext;
    private final Object links;

    ConnectionsFixture(NearbyRunner runner, Activity app) throws Exception {
        this.runner = runner;
        this.app = app;
        endpointType = app.getClassLoader().loadClass("app.peerspec.phone.PhoneClient$SavedConnection");
        endpoint = endpointType.getDeclaredConstructor(String.class, int.class, String.class);
        endpoint.setAccessible(true);
        links = NearbyRunner.field(app, "hotspotLinks").get(app);
        Class<?> clientType = NearbyRunner.field(app, "client").getType();
        clientConstructor = clientType.getDeclaredConstructor(Context.class, links.getClass());
        clientConstructor.setAccessible(true);
        fixtureContext = new ContextWrapper(app) {
            @Override public SharedPreferences getSharedPreferences(String name, int mode) {
                return app.getSharedPreferences(PREFS, mode);
            }
        };
    }

    void run(boolean screenshots) throws Exception {
        app.deleteSharedPreferences(PREFS);
        Object saved = endpoint.newInstance("192.168.56.1", 37841, "ab".repeat(32));
        Object client = clientConstructor.newInstance(fixtureContext, links);
        JSONObject catalog = new JSONObject().put("projects", new JSONArray())
                .put("standalone_specifications", new JSONArray()).put("computer_name", NAME);
        try {
            runner.onMain(() -> {
                NearbyRunner.field(app, "pollingActive").setBoolean(app, false);
                method(app, "stopDiscovery").invoke(app);
                NearbyRunner.field(app, "client").set(app, client);
                method(client, "remember", endpointType).invoke(client, saved);
                NearbyRunner.field(app, "saved").set(app, saved);
                NearbyRunner.field(app, "computerPaused").setBoolean(app, false);
                method(app, "showHome").invoke(app);
                return null;
            });
            checkSwitch("Connect to Paired computer", false);

            Method storeName = method(client, "rememberComputerName", endpointType, JSONObject.class);
            storeName.invoke(client, saved, catalog);
            Object reopened = clientConstructor.newInstance(fixtureContext, links);
            storeName.invoke(reopened, saved, new JSONObject());
            runner.onMain(() -> {
                NearbyRunner.field(app, "client").set(app, reopened);
                method(app, "showHome").invoke(app);
                return null;
            });
            checkSwitch("Connect to " + NAME, false);
            if (screenshots) capture("saved");
            click("Add connection");
            find("Nearby devices");
            click("Find devices");
            runner.onMain(() -> {
                method(app, "showNearbyPairFailure", String.class, Runnable.class)
                        .invoke(app, "Pairing was interrupted.", (Runnable) () -> {
                            throw new AssertionError("Finding devices retried the failed computer.");
                        });
                return null;
            });
            click("Find devices");
            find("Nearby devices");
            find("Scan QR code");
            runner.onMain(() -> { app.onBackPressed(); return null; });
            checkSwitch("Connect to " + NAME, false);

            runner.onMain(() -> {
                method(app, "showCatalog", JSONObject.class).invoke(app, catalog);
                return null;
            });
            click("Computer connected. Connection details");
            checkSwitch("Disconnect from " + NAME, true);
            if (screenshots) capture("active");
            click("Add connection");
            find("Scan QR code");
            runner.onMain(() -> { app.onBackPressed(); return null; });
            checkSwitch("Disconnect from " + NAME, true);
            if (!"CATALOG".equals(runner.onMain(() -> NearbyRunner.field(app, "page").get(app).toString()))) {
                throw new IllegalStateException("Backing out of Add connection abandoned the current workspace.");
            }
            runner.onMain(() -> {
                Dialog dialog = (Dialog) NearbyRunner.field(app, "connectionsDialog").get(app);
                ArrayList<View> controls = new ArrayList<>();
                dialog.getWindow().getDecorView().findViewsWithText(controls, "Disconnect from " + NAME,
                        View.FIND_VIEWS_WITH_CONTENT_DESCRIPTION);
                if (controls.size() != 1 || !(controls.get(0) instanceof Switch toggle)) {
                    throw new IllegalStateException("Missing native session switch.");
                }
                // Dragging the thumb updates checked state directly, without calling performClick.
                toggle.setChecked(false);
                return null;
            });
            checkSwitch("Reconnect to " + NAME, false);
            checkReconnectAndUnpair(reopened, saved);

            method(reopened, "forget", endpointType).invoke(reopened, saved);
            Object replacement = endpoint.newInstance("192.168.56.1", 37841, "cd".repeat(32));
            method(reopened, "remember", endpointType).invoke(reopened, replacement);
            storeName.invoke(reopened, saved, catalog);
            if (method(reopened, "computerName", endpointType).invoke(reopened, replacement) != null) {
                throw new IllegalStateException("A late name crossed into a different pairing.");
            }
        } finally {
            runner.onMain(() -> { app.finish(); return null; });
            app.deleteSharedPreferences(PREFS);
        }
    }

    private static Method method(Object target, String name, Class<?>... arguments) throws Exception {
        Method result = target.getClass().getDeclaredMethod(name, arguments);
        result.setAccessible(true);
        return result;
    }

    private void checkPausedQr(Object client, Object saved) throws Exception {
        String scannedHost = "192.168.56.7";
        Object scanned = endpoint.newInstance(scannedHost, 37841, "ab".repeat(32));
        Method scan = method(app, "queueScannedPairing", endpointType);
        runner.onMain(() -> {
            method(app, "showNearby").invoke(app);
            scan.invoke(app, scanned);
            return null;
        });
        find("Reconnect");
        runner.onMain(() -> { app.onBackPressed(); return null; });
        find("Scan QR code");
        runner.onMain(() -> {
            if (!Boolean.TRUE.equals(method(client, "isPaused", endpointType).invoke(client, saved))
                    || NearbyRunner.field(app, "opening").get(app) != null) {
                throw new IllegalStateException("Scanning or dismissing resumed the paused computer.");
            }
            scan.invoke(app, scanned);
            return null;
        });
        click("Reconnect");
        runner.onMain(() -> {
            Object opening = NearbyRunner.field(app, "opening").get(app);
            Object stored = method(client, "savedConnection").invoke(client);
            if (opening == null || !scannedHost.equals(method(opening, "host").invoke(opening))
                    || scannedHost.equals(NearbyRunner.field(stored, "host").get(stored))
                    || !Boolean.TRUE.equals(method(client, "isPaused", endpointType).invoke(client, saved))) {
                throw new IllegalStateException("QR reconnect must verify the scanned address before remembering it.");
            }
            method(app, "showHome").invoke(app);
            return null;
        });
    }

    private void checkReconnectAndUnpair(Object client, Object saved) throws Exception {
        ThreadPoolExecutor network = (ThreadPoolExecutor) NearbyRunner.field(app, "network").get(app);
        CountDownLatch started = new CountDownLatch(1);
        CountDownLatch release = new CountDownLatch(1);
        network.submit(() -> {
            started.countDown();
            release.await();
            return null;
        });
        try {
            if (!started.await(5, TimeUnit.SECONDS)) throw new IllegalStateException("Could not hold fixture network queue.");
            // Keep the activity resumed for clicks. Neither synthetic request may leave the worker queue.
            checkPausedQr(client, saved);
            if (network.getQueue().size() != 1) throw new IllegalStateException("Missing QR address check.");
            network.getQueue().clear();
            runner.onMain(() -> {
                method(app, "unpairFromComputer", endpointType).invoke(app, saved);
                if (!NearbyRunner.field(app, "unpairing").getBoolean(app)
                        || network.getQueue().size() != 1) {
                    throw new IllegalStateException("Unpair did not reach the network boundary.");
                }
                assertUnpairControls(app.getWindow().getDecorView());
                method(app, "showNearby").invoke(app);
                if (!"HOME".equals(NearbyRunner.field(app, "page").get(app).toString())) {
                    throw new IllegalStateException("Pairing another PC interrupted an outstanding unpair.");
                }
                return null;
            });
        } finally {
            // The fixture exercises the pending state; discard the synthetic request before releasing the worker.
            network.getQueue().clear();
            release.countDown();
        }
    }

    private static void assertUnpairControls(View view) {
        if (!view.isShown()) return;
        boolean add = android.text.TextUtils.equals("Add connection", view.getContentDescription())
                || view instanceof TextView label && android.text.TextUtils.equals("Add connection", label.getText());
        if (view.isEnabled() && view.isClickable()
                && (view instanceof Switch || add)) {
            throw new IllegalStateException("An enabled connection control remained available during unpair.");
        }
        if (view instanceof ViewGroup group) {
            for (int i = 0; i < group.getChildCount(); i++) assertUnpairControls(group.getChildAt(i));
        }
    }

    private void checkSwitch(String label, boolean checked) {
        AccessibilityNodeInfo toggle = find(label);
        if (!toggle.isCheckable() || toggle.isChecked() != checked || !toggle.isEnabled()) {
            throw new IllegalStateException("Wrong switch state: " + label);
        }
    }

    private void click(String label) {
        if (!find(label).performAction(AccessibilityNodeInfo.ACTION_CLICK)) {
            throw new IllegalStateException("Could not click " + label);
        }
    }

    /** Check the active window, including accessibility descriptions in dialogs. */
    private AccessibilityNodeInfo find(String label) {
        long deadline = SystemClock.elapsedRealtime() + 5_000;
        do {
            runner.waitForIdleSync();
            AccessibilityNodeInfo root = runner.getUiAutomation().getRootInActiveWindow();
            if (root != null && android.text.TextUtils.equals(app.getPackageName(), root.getPackageName())) {
                AccessibilityNodeInfo found = scan(root, label);
                if (found != null) return found;
            }
            SystemClock.sleep(50);
        } while (SystemClock.elapsedRealtime() < deadline);
        throw new IllegalStateException("Missing connection control: " + label);
    }

    private AccessibilityNodeInfo scan(AccessibilityNodeInfo node, String label) {
        CharSequence description = node.getContentDescription();
        CharSequence text = node.getText();
        if ((text != null && ADDRESS.matcher(text).find())
                || (description != null && ADDRESS.matcher(description).find())) {
            throw new IllegalStateException("A device label exposes a network address.");
        }
        AccessibilityNodeInfo found = android.text.TextUtils.equals(label, text)
                || android.text.TextUtils.equals(label, description) ? node : null;
        for (int i = 0; i < node.getChildCount(); i++) {
            AccessibilityNodeInfo child = node.getChild(i);
            if (child != null && child.isVisibleToUser()) {
                AccessibilityNodeInfo match = scan(child, label);
                if (found == null) found = match;
            }
        }
        return found;
    }

    private void capture(String state) throws Exception {
        java.io.File output = app.getExternalCacheDir();
        if (output == null) throw new java.io.IOException("No emulator cache available for screenshots");
        Bitmap image = runner.getUiAutomation().takeScreenshot();
        if (image == null) throw new IllegalStateException("Could not capture " + state);
        try (FileOutputStream target = new FileOutputStream(
                new java.io.File(output, "connections-" + state + ".png"))) {
            if (!image.compress(Bitmap.CompressFormat.PNG, 100, target)) throw new java.io.IOException("Could not write screenshot");
        } finally {
            image.recycle();
        }
    }
}
