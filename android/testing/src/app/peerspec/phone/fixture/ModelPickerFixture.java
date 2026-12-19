package app.peerspec.phone.fixture;

import android.app.Activity;
import android.app.AlertDialog;
import android.content.Context;
import android.content.SharedPreferences;
import android.view.View;
import android.widget.Button;
import android.widget.RadioButton;
import android.widget.TextView;

import org.json.JSONArray;
import org.json.JSONObject;

import java.lang.reflect.Constructor;
import java.lang.reflect.Field;
import java.lang.reflect.Method;
import java.util.ArrayList;
import java.util.concurrent.Callable;
import java.util.concurrent.ConcurrentLinkedQueue;
import java.util.concurrent.Executor;
import java.util.function.Consumer;

/** Drives the production picker while controlling exactly when the PC's model list arrives. */
final class ModelPickerFixture {
    private static final String PREFERENCES = "model-picker-fixture";
    private static final String OPTIONS = """
            {"ok":true,"data":{"models":[
               {"provider":"codex","model_id":"first","label":"First model","efforts":["medium"],"default_effort":"medium"},
               {"provider":"codex","model_id":"second","label":"Second model","efforts":["medium","high"],"default_effort":"medium"}
             ],"selection":{"provider":"codex","model_id":"first","effort":"medium"}}}
            """;
    private final NearbyRunner runner;
    private final Activity app;
    private final Constructor<?> constructor;
    private final Method refresh;
    private final Method close;
    private final Field dialog;
    private final ConcurrentLinkedQueue<Runnable> requests = new ConcurrentLinkedQueue<>();
    private Object picker;
    private Button chip;

    ModelPickerFixture(NearbyRunner runner, Activity app) throws Exception {
        this.runner = runner;
        this.app = app;
        Class<?> type = app.getClassLoader().loadClass("app.peerspec.phone.ComposerModelPicker");
        constructor = type.getDeclaredConstructor(Activity.class, SharedPreferences.class, String.class,
                Button.class, Runnable.class);
        refresh = type.getDeclaredMethod("refresh", Executor.class, Callable.class, Consumer.class, boolean.class);
        close = type.getDeclaredMethod("close");
        dialog = type.getDeclaredField("dialog");
        constructor.setAccessible(true);
        refresh.setAccessible(true);
        close.setAccessible(true);
        dialog.setAccessible(true);
    }

    void run() throws Exception {
        app.deleteSharedPreferences(PREFERENCES);
        try {
            beginPrefetch("warm");
            finishRequest();
            runner.onMain(() -> {
                AlertDialog choices = open();
                stageHighEffort(choices);
                clickButton(choices, AlertDialog.BUTTON_NEGATIVE);
                return null;
            });
            runner.waitForIdleSync();
            runner.onMain(() -> {
                require("First model · medium".contentEquals(chip.getText()), "Cancel changed the draft");
                AlertDialog choices = open();
                stageHighEffort(choices);
                clickButton(choices, AlertDialog.BUTTON_POSITIVE);
                return null;
            });
            runner.waitForIdleSync();
            runner.onMain(() -> {
                require("Second model · high".contentEquals(chip.getText()), "Apply lost the model or reasoning");
                require(requests.isEmpty(), "Opening fresh choices requested them again");
                return null;
            });

            beginPrefetch("cold");
            AlertDialog waiting = runner.onMain(this::open);
            finishRequest();
            runner.onMain(() -> {
                require(currentDialog() == waiting && waiting.isShowing(), "Loading replaced the native dialog");
                require(text(waiting, "Second model") instanceof RadioButton, "Cold picker never displayed choices");
                clickButton(waiting, AlertDialog.BUTTON_NEGATIVE);
                return null;
            });
            runner.waitForIdleSync();

            changedEffortDuringRefresh();
            for (boolean leaveComposer : new boolean[]{false, true}) {
                beginPrefetch(leaveComposer ? "leave" : "cancel");
                AlertDialog dismissed = runner.onMain(() -> {
                    AlertDialog loading = open();
                    if (leaveComposer) close.invoke(picker);
                    else clickButton(loading, AlertDialog.BUTTON_NEGATIVE);
                    return loading;
                });
                runner.waitForIdleSync();
                finishRequest();
                runner.onMain(() -> {
                    require(!dismissed.isShowing() && (currentDialog() == null || !currentDialog().isShowing()),
                            "Dismissed picker reopened after its model list arrived");
                    return null;
                });
            }
        } finally {
            runner.onMain(() -> {
                if (picker != null) close.invoke(picker);
                app.finish();
                return null;
            });
            app.deleteSharedPreferences(PREFERENCES);
        }
    }

    private void changedEffortDuringRefresh() throws Exception {
        beginPrefetch("changed-effort");
        finishRequest();
        AlertDialog choices = runner.onMain(() -> {
            refreshMediumOnly("Second model");
            AlertDialog active = open();
            stageHighEffort(active);
            return active;
        });
        finishRequest();
        runner.onMain(() -> {
            assertEffortNeedsSelection(choices, "Second model");
            refreshMediumOnly("Renamed model");
            return null;
        });
        finishRequest();
        runner.onMain(() -> {
            assertEffortNeedsSelection(choices, "Renamed model");
            select(choices, "medium");
            clickButton(choices, AlertDialog.BUTTON_POSITIVE);
            return null;
        });
        runner.waitForIdleSync();
        runner.onMain(() -> {
            require("Renamed model · medium".contentEquals(chip.getText()), "Explicit effort choice was lost");
            return null;
        });
    }

    private void assertEffortNeedsSelection(AlertDialog choices, String label) throws Exception {
        require(currentDialog() == choices && choices.isShowing(), "Refresh replaced the open dialog");
        require(text(choices, label) instanceof RadioButton model && model.isChecked(), "Refresh lost the model");
        require(text(choices, "medium") instanceof RadioButton level && !level.isChecked()
                        && !choices.getButton(AlertDialog.BUTTON_POSITIVE).isEnabled(),
                "Refresh silently substituted a reasoning level");
    }

    private void refreshMediumOnly(String label) throws Exception {
        refresh(false, () -> {
            JSONObject response = new JSONObject(OPTIONS);
            response.getJSONObject("data").getJSONArray("models").getJSONObject(1)
                    .put("label", label).put("efforts", new JSONArray().put("medium"));
            return response;
        });
    }

    private void beginPrefetch(String draft) throws Exception {
        runner.onMain(() -> {
            if (picker != null) close.invoke(picker);
            chip = new Button(app);
            picker = constructor.newInstance(app, app.getSharedPreferences(PREFERENCES, Context.MODE_PRIVATE),
                    draft, chip, (Runnable) () -> {});
            refresh(false);
            return null;
        });
    }

    private void finishRequest() {
        Runnable read = requests.poll();
        require(read != null && requests.isEmpty(), "Expected one model list request");
        read.run();
        runner.waitForIdleSync();
    }

    private AlertDialog open() throws Exception {
        refresh(true);
        AlertDialog active = currentDialog();
        require(active != null && active.isShowing(), "Tap did not open the model picker immediately");
        require(!"Model and reasoning".contentEquals(chip.getText()) && text(active, "Model and reasoning") == null,
                "Picker flashed the old placeholder");
        return active;
    }

    private void refresh(boolean open) throws Exception {
        refresh(open, () -> new JSONObject(OPTIONS));
    }

    private void refresh(boolean open, Callable<JSONObject> read) throws Exception {
        refresh.invoke(picker, (Executor) requests::add, read, (Consumer<JSONObject>) data -> {}, open);
    }

    private AlertDialog currentDialog() throws IllegalAccessException {
        return (AlertDialog) dialog.get(picker);
    }

    private static void stageHighEffort(AlertDialog active) {
        select(active, "Second model");
        select(active, "high");
    }

    private static void select(AlertDialog active, String label) {
        if (!(text(active, label) instanceof RadioButton row)) throw new IllegalStateException("Missing " + label);
        row.performClick();
        require(row.isChecked(), "Could not select " + label);
    }

    private static TextView text(AlertDialog active, String label) {
        ArrayList<View> matches = new ArrayList<>();
        active.getWindow().getDecorView().findViewsWithText(matches, label, View.FIND_VIEWS_WITH_TEXT);
        for (View match : matches) {
            if (match instanceof TextView view && label.contentEquals(view.getText())) return view;
        }
        return null;
    }

    private static void clickButton(AlertDialog active, int which) {
        Button action = active.getButton(which);
        require(action != null && action.isEnabled() && action.getVisibility() == View.VISIBLE && action.performClick(),
                "Requested dialog action is unavailable");
    }

    private static void require(boolean condition, String message) {
        if (!condition) throw new IllegalStateException(message);
    }
}
