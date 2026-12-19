package app.peerspec.phone.fixture;

import android.app.Activity;
import android.app.Dialog;
import android.content.Context;
import android.content.ContextWrapper;
import android.content.SharedPreferences;
import android.graphics.Bitmap;
import android.view.View;
import android.widget.EditText;
import android.widget.TextView;

import org.json.JSONArray;
import org.json.JSONObject;

import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.lang.reflect.Method;
import java.util.ArrayList;
import java.util.List;
import java.util.UUID;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.ThreadPoolExecutor;
import java.util.concurrent.TimeUnit;

import static app.peerspec.phone.fixture.NearbyRunner.field;

/** Switch between two fixture-only pairings. Hold the network worker until all requests are discarded. */
final class SwitchComputerFixture {
    private static final String SPEC = "checkout";
    private static final String DISCUSSION = "review";
    private final NearbyRunner runner;
    private final Activity app;
    private final String store = "switch-computer-" + UUID.randomUUID();
    private final Class<?> endpointType;
    private final Object client;
    private final Computer laptop;
    private final Computer studio;

    private record Computer(Object endpoint, String pin, String name, String title, String draft) {}

    SwitchComputerFixture(NearbyRunner runner, Activity app) throws Exception {
        this.runner = runner;
        this.app = app;
        Object original = field(app, "client").get(app);
        if (!computers(original).isEmpty() || method(original, "pendingFinish").invoke(original) != null
                || method(original, "pendingUnpair").invoke(original) != null) {
            throw new IllegalStateException("Switching requires an unpaired disposable emulator.");
        }
        Context context = new ContextWrapper(app) {
            @Override public SharedPreferences getSharedPreferences(String name, int mode) {
                return app.getSharedPreferences(store, mode);
            }
        };
        Object links = field(app, "hotspotLinks").get(app);
        var constructor = original.getClass().getDeclaredConstructor(Context.class, links.getClass());
        constructor.setAccessible(true);
        client = constructor.newInstance(context, links);
        endpointType = field(app, "saved").getType();
        laptop = computer("192.168.56.1", "Laptop", "Guest checkout", "Keep guest checkout available.");
        studio = computer("192.168.56.2", "Studio PC", "Payment methods", "Compare the payment options.");
    }

    private Computer computer(String address, String name, String title, String draft) throws Exception {
        var constructor = endpointType.getDeclaredConstructor(String.class, int.class, String.class);
        constructor.setAccessible(true);
        String pin = UUID.randomUUID().toString().replace("-", "").repeat(2);
        return new Computer(constructor.newInstance(address, 37841, pin), pin, name, title, draft);
    }

    void run(boolean screenshots) throws Exception {
        var network = (ThreadPoolExecutor) field(app, "network").get(app);
        CountDownLatch started = new CountDownLatch(1);
        CountDownLatch release = new CountDownLatch(1);
        network.submit(() -> { started.countDown(); release.await(); return null; });
        try {
            if (!started.await(5, TimeUnit.SECONDS)) throw new IllegalStateException("Network worker unavailable.");
            runner.onMain(() -> {
                field(app, "pollingActive").setBoolean(app, false);
                method(app, "stopDiscovery").invoke(app);
                field(app, "client").set(app, client);
                Method remember = method(client, "remember", endpointType);
                remember.invoke(client, studio.endpoint());
                method(client, "rememberComputerName", endpointType, JSONObject.class)
                        .invoke(client, studio.endpoint(), catalog(studio));
                remember.invoke(client, laptop.endpoint());
                require(computers(client).size() == 2, "Pairing a second PC lost the first.");
                field(app, "saved").set(app, laptop.endpoint());
                method(app, "showCatalog", JSONObject.class).invoke(app, catalog(laptop));
                openConversation(laptop);
                return null;
            });
            switchTo(studio, screenshots);
            runner.onMain(() -> { openConversation(studio); return null; });
            switchTo(laptop, false);
            checkRestored(laptop);
            switchTo(studio, false);
            checkRestored(studio);
            showConnections();
            runner.onMain(() -> {
                click(dialogRoot(), "Disconnect from Studio PC");
                Method paused = method(client, "isPaused", endpointType);
                require(Boolean.TRUE.equals(paused.invoke(client, studio.endpoint()))
                                && Boolean.FALSE.equals(paused.invoke(client, laptop.endpoint()))
                                && computers(client).size() == 2,
                        "Disconnect affected the wrong computer or forgot a pairing.");
                checkPausedPairing();
                return null;
            });
        } finally {
            try {
                runner.onMain(() -> {
                    method(app, "invalidateComputerWork").invoke(app);
                    app.finish();
                    for (Object endpoint : computers(client)) {
                        method(client, "selectComputer", endpointType).invoke(client, endpoint);
                        method(client, "forget", endpointType).invoke(client, endpoint);
                    }
                    return null;
                });
            } finally {
                network.getQueue().clear();
                release.countDown();
                app.getPreferences(Context.MODE_PRIVATE).edit()
                        .remove(draftKey(laptop)).remove(draftKey(studio)).commit();
                app.deleteSharedPreferences(store);
            }
        }
    }

    @SuppressWarnings("unchecked")
    private void checkPausedPairing() throws Exception {
        method(app, "showPairingForm").invoke(app);
        TextView address = (TextView) field(app, "pairingAddress").get(app);
        address.setText("Old Wi-Fi address");
        field(app, "pollingActive").setBoolean(app, true);
        method(app, "localLinksChanged").invoke(app);
        field(app, "pollingActive").setBoolean(app, false);
        require(!"Old Wi-Fi address".contentEquals(address.getText()), "Paused PC left pairing address stale.");

        var page = field(app, "page");
        var recovery = page.getType().getDeclaredField("PAIR_RECOVERY");
        recovery.setAccessible(true);
        page.set(app, recovery.get(null));
        require(Boolean.TRUE.equals(method(app, "canPoll").invoke(app)),
                "A paused computer blocked another computer’s pending pairing recovery.");

        method(app, "switchComputer", endpointType).invoke(app, laptop.endpoint());
        method(app, "showHome").invoke(app);
        var route = app.getClassLoader().loadClass("app.peerspec.phone.MainActivity$NearbyRoute")
                .getDeclaredConstructor(String.class, String.class, endpointType, boolean.class, long.class);
        route.setAccessible(true);
        var routes = (java.util.Map<String, Object>) field(app, "nearbyRoutes").get(app);
        routes.put("wifi:studio", route.newInstance("wifi:studio", studio.name(), studio.endpoint(), false, 0L));
        method(app, "refreshNearbyLabels").invoke(app);
        require(((java.util.Map<?, ?>) field(app, "nearbyRows").get(app)).isEmpty()
                && routes.containsKey("wifi:studio"), "Inactive PC duplicated or lost its route.");

        var endpoint = endpointType.getDeclaredConstructor(String.class, int.class, String.class);
        endpoint.setAccessible(true);
        String moved = "192.168.56.3";
        method(app, "queueScannedPairing", endpointType).invoke(app, endpoint.newInstance(moved, 37841, studio.pin()));
        Object before = method(client, "savedConnection").invoke(client);
        require(laptop.pin().equals(field(before, "hostPin").get(before)),
                "Scanning a paused PC changed selection without asking.");
        NearbyRunner.namedView(app, "Reconnect", true).performClick();
        Object opening = field(app, "opening").get(app);
        Object selected = method(client, "savedConnection").invoke(client);
        require(opening != null && studio.pin().equals(method(opening, "pcPin").invoke(opening))
                        && moved.equals(method(opening, "host").invoke(opening))
                        && studio.pin().equals(field(selected, "hostPin").get(selected))
                        && !moved.equals(field(selected, "host").get(selected))
                        && Boolean.TRUE.equals(method(client, "isPaused", endpointType).invoke(client, selected)),
                "QR reconnect lost the candidate address or trusted it before authentication.");
        method(app, "startScannedPairing", endpointType).invoke(app, laptop.endpoint());
        Object next = field(app, "opening").get(app);
        require(next != null && laptop.pin().equals(method(next, "pcPin").invoke(next)),
                "An approved, unpaused PC was prompted to pair again.");
    }

    private void openConversation(Computer pc) throws Exception {
        require("CATALOG".equals(field(app, "page").get(app).toString()), "First visit reused another PC’s page.");
        Class<?> position = app.getClassLoader().loadClass("app.peerspec.phone.MainActivity$DiscussionListPosition");
        method(app, "showThread", String.class, String.class, String.class, position)
                .invoke(app, SPEC, DISCUSSION, pc.title(), null);
        EditText draft = composer();
        require(draft.length() == 0, "A new PC inherited a draft.");
        draft.setText(pc.draft());
    }

    private EditText composer() throws Exception {
        method(app, "renderComposer", String.class, String.class).invoke(app, SPEC, DISCUSSION);
        return (EditText) field(app, "composerView").get(app);
    }

    private void checkRestored(Computer pc) throws Exception {
        runner.onMain(() -> {
            require("THREAD".equals(field(app, "page").get(app).toString())
                            && SPEC.equals(field(app, "currentSpecification").get(app))
                            && DISCUSSION.equals(field(app, "currentDiscussion").get(app))
                            && pc.title().contentEquals(((TextView) field(app, "toolbarTitle").get(app)).getText()),
                    "Returning to a computer lost its conversation.");
            require(pc.draft().contentEquals(composer().getText()), "The restored draft belongs to another computer.");
            return null;
        });
    }

    private void showConnections() throws Exception {
        runner.waitForIdleSync();
        runner.onMain(() -> {
            click((View) field(app, "workbenchTabs").get(app), "Computers");
            return null;
        });
        runner.waitForIdleSync();
    }

    private void switchTo(Computer pc, boolean screenshot) throws Exception {
        showConnections();
        if (screenshot) capture();
        runner.onMain(() -> {
            click(dialogRoot(), "Switch to " + pc.name());
            Object opening = field(app, "opening").get(app);
            Object selected = method(client, "savedConnection").invoke(client);
            require(opening != null && pc.pin().equals(method(opening, "pcPin").invoke(opening))
                            && selected != null && pc.pin().equals(field(selected, "hostPin").get(selected))
                            && field(app, "composerView").get(app) == null,
                    "Switch did not open the selected PC or exposed the previous composer.");
            method(app, "openComputerCatalog", JSONObject.class).invoke(app, catalog(pc));
            TextView active = (TextView) field(app, "activeComputer").get(app);
            require(active.isShown() && pc.name().contentEquals(active.getText()), "Wrong active computer label.");
            return null;
        });
    }

    private View dialogRoot() throws Exception {
        Dialog dialog = (Dialog) field(app, "connectionsDialog").get(app);
        return dialog.getWindow().getDecorView();
    }

    private static void click(View root, String label) {
        var matches = new ArrayList<View>();
        root.findViewsWithText(matches, label, View.FIND_VIEWS_WITH_CONTENT_DESCRIPTION);
        require(matches.size() == 1 && matches.get(0).isShown() && matches.get(0).isEnabled()
                        && matches.get(0).isClickable(), "Missing computer action " + label);
        // CompoundButton notifies its checked listener even when it has no OnClickListener.
        // Each caller verifies the resulting selection or pause state.
        matches.get(0).performClick();
    }

    private static JSONObject catalog(Computer pc) throws Exception {
        return new JSONObject().put("computer_name", pc.name()).put("projects", new JSONArray())
                .put("standalone_specifications", new JSONArray().put(
                        new JSONObject().put("id", SPEC).put("title", "Checkout flow")));
    }

    private static String draftKey(Computer pc) {
        return "draft:" + pc.pin() + ":" + SPEC + ":" + DISCUSSION;
    }

    private static List<?> computers(Object client) throws Exception {
        return (List<?>) method(client, "savedComputers").invoke(client);
    }

    private static Method method(Object owner, String name, Class<?>... params) throws Exception {
        Method result = owner.getClass().getDeclaredMethod(name, params);
        result.setAccessible(true);
        return result;
    }

    private void capture() throws Exception {
        runner.getUiAutomation().waitForIdle(250, 4000);
        Bitmap image = runner.getUiAutomation().takeScreenshot();
        try (var out = new FileOutputStream(new File(app.getExternalCacheDir(), "connections-switch.png"))) {
            if (!image.compress(Bitmap.CompressFormat.PNG, 100, out)) throw new IOException("Screenshot failed.");
        } finally { image.recycle(); }
    }

    private static void require(boolean condition, String reason) {
        if (!condition) throw new IllegalStateException(reason);
    }
}
