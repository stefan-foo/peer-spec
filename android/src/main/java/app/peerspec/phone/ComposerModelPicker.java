package app.peerspec.phone;

import android.app.Activity;
import android.app.AlertDialog;
import android.content.SharedPreferences;
import android.os.SystemClock;
import android.view.Gravity;
import android.view.View;
import android.widget.Button;
import android.widget.FrameLayout;
import android.widget.LinearLayout;
import android.widget.ProgressBar;
import android.widget.TextView;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

import java.util.ArrayList;
import java.util.Collections;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.concurrent.Callable;
import java.util.concurrent.Executor;
import java.util.function.Consumer;

/** A model picker belongs to one composer. Only Apply or an explicit reset edits its draft. */
final class ComposerModelPicker {
    private static final long OPTIONS_FRESH_MS = 30_000;
    private final Activity activity;
    private final SharedPreferences preferences;
    private final String key;
    private final Button button;
    private final Runnable changed;
    private ComposerModelChoice pending;
    private ComposerModelChoice onPc;
    private ComposerModelChoice configuredPc;
    private List<ComposerModelChoice.Model> models = Collections.emptyList();
    private boolean unavailable;
    private boolean loading;
    private String loadFailure;
    private long loadGeneration;
    private long lastOptionsAt = -1;
    private AlertDialog dialog;
    private FrameLayout dialogBody;
    private ModelMenu menu;

    ComposerModelPicker(Activity activity, SharedPreferences preferences, String draftKey, Button button, Runnable changed) {
        this.activity = activity;
        this.preferences = preferences;
        this.key = "model:" + draftKey;
        this.button = button;
        this.changed = changed;
        String stored = preferences.getString(key, null);
        if (stored != null) {
            try {
                pending = choiceFrom(new JSONObject(stored));
            } catch (JSONException error) {
                unavailable = true;
            }
        }
        updateButton();
    }

    ComposerModelChoice pending() { return pending; }
    boolean blocksSend() { return unavailable || loading && pending != null; }
    void setEnabled(boolean enabled) { button.setEnabled(enabled); }
    void setVisible(boolean visible) { button.setVisibility(visible ? View.VISIBLE : View.GONE); }
    void clearAfterSend(SharedPreferences.Editor editor) {
        editor.remove(key);
        if (pending != null) {
            onPc = pending;
            configuredPc = pending;
        }
        pending = null;
        unavailable = false;
        updateButton();
    }

    void close() {
        loadGeneration++;
        if (dialog != null) dialog.dismiss();
        dialog = null;
        dialogBody = null;
        menu = null;
    }

    void refresh(Executor network, Callable<JSONObject> readOptions,
            Consumer<JSONObject> optionsChanged, boolean openPicker) {
        if (openPicker) {
            if (dialog != null && dialog.isShowing()) return;
            openDialog();
            if (lastOptionsAt >= 0 && loadFailure == null && !models.isEmpty()) {
                showModels(null);
                if (SystemClock.elapsedRealtime() - lastOptionsAt < OPTIONS_FRESH_MS) return;
            } else {
                ProgressBar progress = new ProgressBar(activity);
                progress.setContentDescription("Loading models");
                int size = Math.round(32 * activity.getResources().getDisplayMetrics().density);
                FrameLayout.LayoutParams params = new FrameLayout.LayoutParams(size, size, Gravity.CENTER);
                params.setMargins(0, size / 2, 0, size / 2);
                dialogBody.addView(progress, params);
            }
        }
        if (loading) return;
        loading = true;
        loadFailure = null;
        long generation = ++loadGeneration;
        updateButton();
        changed.run();
        network.execute(() -> {
            try {
                JSONObject response = readOptions.call();
                activity.runOnUiThread(() -> {
                    if (!isCurrent(generation)) return;
                    if (!response.optBoolean("ok")) {
                        String error = response.optString("error", "");
                        // Older desktops report an unknown operation through the public "invalid request" error.
                        boolean rejected = "invalid request".equals(error);
                        if (rejected && pending != null) unavailable = true;
                        finishRefresh(rejected
                                ? "Your PC rejected the model settings request. If it is running an older PeerSpec, update it to choose a model here."
                                : "Your PC could not provide its model choices.");
                        return;
                    }
                    try {
                        JSONObject data = response.getJSONObject("data");
                        boolean optionsChangedInMenu = applyOptions(data);
                        optionsChanged.accept(data);
                        lastOptionsAt = SystemClock.elapsedRealtime();
                        finishRefresh(null, optionsChangedInMenu);
                    } catch (JSONException error) {
                        finishRefresh("Your PC returned incomplete model settings.");
                    }
                });
            } catch (Exception error) {
                activity.runOnUiThread(() -> {
                    if (isCurrent(generation)) finishRefresh(
                            "Couldn’t reach your PC. Check the connection and try again.");
                });
            }
        });
    }

    private boolean isCurrent(long generation) {
        return generation == loadGeneration && !activity.isFinishing() && !activity.isDestroyed();
    }

    private void finishRefresh(String failure) {
        finishRefresh(failure, false);
    }

    private void finishRefresh(String failure, boolean optionsChangedInMenu) {
        loading = false;
        loadFailure = failure;
        updateButton();
        changed.run();
        if (dialog == null || !dialog.isShowing()) return;
        if (failure != null) showUnavailable(failure);
        else if (menu == null || optionsChangedInMenu) showModels(menu);
    }

    private boolean applyOptions(JSONObject data) throws JSONException {
        JSONArray rows = data.getJSONArray("models");
        List<ComposerModelChoice.Model> listed = new ArrayList<>();
        for (int i = 0; i < rows.length(); i++) {
            JSONObject row = rows.getJSONObject(i);
            JSONArray levels = row.getJSONArray("efforts");
            List<String> efforts = new ArrayList<>();
            for (int j = 0; j < levels.length(); j++) efforts.add(levels.getString(j));
            if (!efforts.isEmpty()) {
                ComposerModelChoice.Model model = new ComposerModelChoice.Model(row.getString("provider"),
                        row.getString("model_id"), row.getString("label"), efforts, row.getString("default_effort"));
                listed.add(model);
            }
        }
        if (!data.has("selection")) throw new JSONException("Missing PC model selection");
        ComposerModelChoice selected = data.isNull("selection") ? null : choiceFrom(data.getJSONObject("selection"));
        configuredPc = data.isNull("configured_selection") ? selected
                : choiceFrom(data.getJSONObject("configured_selection"));
        boolean changed = !models.equals(listed) || !java.util.Objects.equals(onPc, selected);
        onPc = selected;
        models = listed;
        if (pending != null) unavailable = models.stream()
                .noneMatch(model -> model.matches(pending) && model.efforts().contains(pending.effort()));
        return changed;
    }

    private void openDialog() {
        menu = null;
        dialogBody = new FrameLayout(activity);
        AlertDialog.Builder picker = new AlertDialog.Builder(activity)
                .setTitle("Model")
                .setView(dialogBody)
                .setNegativeButton(android.R.string.cancel, null)
                .setPositiveButton("Apply", null);
        if (pending != null || unavailable) {
            picker.setNeutralButton("Use PC setting", (shown, which) -> {
                if (shown == dialog) save(null);
            });
        }
        dialog = picker.show();
        dialog.getButton(AlertDialog.BUTTON_POSITIVE).setVisibility(View.GONE);
        dialog.setOnDismissListener(closed -> {
            if (closed == dialog) {
                dialog = null;
                dialogBody = null;
                menu = null;
            }
        });
    }

    private void showModels(ModelMenu previous) {
        if (models.isEmpty()) {
            showUnavailable("No models available. Check your agent settings.");
            return;
        }
        dialogBody.removeAllViews();
        menu = new ModelMenu(previous);
        dialogBody.addView(menu.scroll);
        menu.apply = dialog.getButton(AlertDialog.BUTTON_POSITIVE);
        menu.apply.setVisibility(View.VISIBLE);
        menu.apply.setEnabled(menu.choice != null);
        AlertDialog shown = dialog;
        ModelMenu displayed = menu;
        menu.apply.setOnClickListener(v -> {
            if (dialog == shown && menu == displayed && displayed.choice != null) {
                save(displayed.choice);
                shown.dismiss();
            }
        });
    }

    /** Staged selection lives in one dialog so Cancel keeps the original draft choice. */
    private final class ModelMenu {
        final android.widget.ScrollView scroll = new android.widget.ScrollView(activity);
        final LinearLayout content = new LinearLayout(activity);
        final android.widget.RadioGroup modelRows = new android.widget.RadioGroup(activity);
        final LinearLayout reasoning = new LinearLayout(activity);
        final Map<Integer, ComposerModelChoice.Model> rows = new HashMap<>();
        ComposerModelChoice choice;
        Button apply;
        boolean edited;

        ModelMenu(ModelMenu previous) {
            int inset = Math.round(16 * activity.getResources().getDisplayMetrics().density);
            content.setOrientation(LinearLayout.VERTICAL);
            content.setPadding(inset, inset / 2, inset, inset / 2);
            scroll.addView(content);
            content.addView(modelRows);
            reasoning.setOrientation(LinearLayout.VERTICAL);
            content.addView(reasoning);
            Map<String, List<ComposerModelChoice.Model>> providers = new java.util.LinkedHashMap<>();
            Map<String, Integer> labels = new HashMap<>();
            for (ComposerModelChoice.Model model : models) {
                providers.computeIfAbsent(model.provider(), k -> new ArrayList<>()).add(model);
                labels.merge(model.provider() + "/" + model.label(), 1, Integer::sum);
            }
            edited = previous != null && previous.edited;
            ComposerModelChoice.Model stagedModel = edited
                    ? previous.rows.get(previous.modelRows.getCheckedRadioButtonId()) : null;
            ComposerModelChoice current = pending != null ? pending : onPc;
            int checked = View.NO_ID;
            for (Map.Entry<String, List<ComposerModelChoice.Model>> provider : providers.entrySet()) {
                if (providers.size() > 1) modelRows.addView(section(provider.getKey()));
                for (ComposerModelChoice.Model model : provider.getValue()) {
                    android.widget.RadioButton row = new android.widget.RadioButton(activity);
                    row.setId(View.generateViewId());
                    row.setText(labels.get(model.provider() + "/" + model.label()) > 1
                            ? model.label() + " · " + model.id() : model.label());
                    row.setMinHeight(3 * inset);
                    modelRows.addView(row);
                    rows.put(row.getId(), model);
                    boolean selected = edited
                            ? stagedModel != null && model.provider().equals(stagedModel.provider()) && model.id().equals(stagedModel.id())
                            : model.matches(current);
                    if (selected) checked = row.getId();
                }
            }
            if (checked != View.NO_ID) {
                modelRows.check(checked);
                ComposerModelChoice.Model selected = rows.get(checked);
                int level = initialLevel(selected);
                // If a refresh withdrew the staged effort, ask for another explicit choice.
                if (edited) level = previous.choice == null ? -1 : selected.efforts().indexOf(previous.choice.effort());
                selectModel(selected, level);
            } else if (edited || unavailable) {
                content.addView(section(edited ? "Selected model unavailable" : "Saved model unavailable"));
            }
            modelRows.setOnCheckedChangeListener((group, id) -> {
                edited = true;
                ComposerModelChoice.Model selected = rows.get(id);
                selectModel(selected, initialLevel(selected));
            });
        }

        int initialLevel(ComposerModelChoice.Model model) {
            int selected = model.initialEffort(pending, onPc);
            return selected < 0 && model.efforts().size() == 1 ? 0 : selected;
        }

        TextView section(String label) {
            TextView heading = new TextView(activity);
            int unit = Math.round(8 * activity.getResources().getDisplayMetrics().density);
            heading.setPadding(0, unit, 0, unit / 2);
            heading.setTextColor(activity.getColor(R.color.phone_text_secondary));
            heading.setTextSize(14);
            heading.setText(label);
            heading.setAccessibilityHeading(true);
            return heading;
        }

        void selectModel(ComposerModelChoice.Model model, int selected) {
            choose(model, selected);
            reasoning.removeAllViews();
            if (selected == 0 && model.efforts().size() == 1 && model.efforts().get(0).equals("default")) return;
            reasoning.addView(section("Reasoning"));
            android.widget.RadioGroup levels = new android.widget.RadioGroup(activity);
            levels.setOrientation(LinearLayout.HORIZONTAL);
            android.widget.HorizontalScrollView strip = new android.widget.HorizontalScrollView(activity);
            strip.setHorizontalScrollBarEnabled(false);
            strip.addView(levels);
            reasoning.addView(strip);
            int unit = Math.round(8 * activity.getResources().getDisplayMetrics().density);
            for (int i = 0; i < model.efforts().size(); i++) {
                android.widget.RadioButton level = new android.widget.RadioButton(activity);
                level.setText(model.efforts().get(i));
                level.setId(View.generateViewId());
                level.setButtonDrawable(null);
                level.setGravity(android.view.Gravity.CENTER);
                level.setMinHeight(6 * unit);
                level.setMinWidth(6 * unit);
                level.setPadding(unit, 0, unit, 0);
                level.setBackgroundResource(R.drawable.reasoning_choice);
                levels.addView(level, LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT);
                if (selected == i) levels.check(level.getId());
            }
            levels.setOnCheckedChangeListener((group, id) -> {
                edited = true;
                choose(model, group.indexOfChild(group.findViewById(id)));
            });
            if (apply != null) scroll.post(() -> scroll.smoothScrollTo(0, reasoning.getTop()));
        }

        void choose(ComposerModelChoice.Model model, int effort) {
            choice = effort < 0 ? null : new ComposerModelChoice(model.provider(), model.id(), model.efforts().get(effort));
            if (apply != null) apply.setEnabled(choice != null);
        }
    }

    private void showUnavailable(String reason) {
        menu = null;
        dialogBody.removeAllViews();
        TextView message = new TextView(activity);
        int inset = Math.round(24 * activity.getResources().getDisplayMetrics().density);
        message.setPadding(inset, inset / 2, inset, inset / 2);
        message.setText(reason);
        message.setAccessibilityLiveRegion(View.ACCESSIBILITY_LIVE_REGION_POLITE);
        dialogBody.addView(message);
        dialog.getButton(AlertDialog.BUTTON_POSITIVE).setVisibility(View.GONE);
    }

    private void save(ComposerModelChoice choice) {
        SharedPreferences.Editor editor = preferences.edit();
        if (choice == null) editor.remove(key);
        else editor.putString(key, toJson(choice).toString());
        editor.apply();
        pending = choice;
        unavailable = false;
        updateButton();
        changed.run();
    }

    private void updateButton() {
        ComposerModelChoice choice = pending != null ? pending : onPc != null ? onPc : configuredPc;
        String label = choice == null ? null : choiceLabel(choice);
        String visible;
        if (unavailable || choice != null && pending == null && onPc == null) visible = "Model unavailable";
        else if (label != null) visible = label;
        else if (loadFailure != null) visible = "Model settings unavailable";
        else visible = "Model";
        if (!visible.contentEquals(button.getText())) {
            button.setText(visible);
            // A weighted button can redraw in place. The footer also needs its new natural width.
            button.requestLayout();
        }
        button.setContentDescription(label != null ? "Change model: " + label : "Change model");
        button.setTooltipText(label != null ? label : visible);
    }

    private String choiceLabel(ComposerModelChoice choice) {
        String label = models.stream().filter(model -> model.matches(choice)).findFirst()
                .map(ComposerModelChoice.Model::label).orElse(choice.modelId());
        return "default".equals(choice.effort()) ? label : label + " · " + choice.effort();
    }

    static JSONObject toJson(ComposerModelChoice choice) {
        try {
            return new JSONObject().put("provider", choice.provider()).put("model_id", choice.modelId())
                    .put("effort", choice.effort());
        } catch (JSONException impossible) {
            throw new IllegalStateException(impossible);
        }
    }

    private static ComposerModelChoice choiceFrom(JSONObject json) throws JSONException {
        return new ComposerModelChoice(json.getString("provider"), json.getString("model_id"), json.getString("effort"));
    }
}
