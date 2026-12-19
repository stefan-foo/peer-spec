package app.peerspec.phone;

import android.app.Activity;
import android.app.AlertDialog;
import android.app.UiModeManager;
import android.content.Context;
import android.content.SharedPreferences;
import android.content.res.Configuration;
import android.graphics.drawable.ClipDrawable;
import android.graphics.drawable.Drawable;
import android.graphics.drawable.LayerDrawable;
import android.os.Build;
import android.view.Gravity;
import android.view.View;
import android.view.ViewGroup;
import android.widget.ArrayAdapter;
import android.widget.CheckedTextView;

/** Phone-local appearance. The system choice leaves night resources under Android's control. */
enum PhoneTheme {
    SYSTEM("System default", UiModeManager.MODE_NIGHT_AUTO, Configuration.UI_MODE_NIGHT_UNDEFINED),
    LIGHT("Light", UiModeManager.MODE_NIGHT_NO, Configuration.UI_MODE_NIGHT_NO),
    DARK("Dark", UiModeManager.MODE_NIGHT_YES, Configuration.UI_MODE_NIGHT_YES);

    private final String label;
    private final int mode;
    private final int nightQualifier;

    PhoneTheme(String label, int mode, int nightQualifier) {
        this.label = label;
        this.mode = mode;
        this.nightQualifier = nightQualifier;
    }

    private static SharedPreferences preferences(Context context) {
        return context.getSharedPreferences("appearance", Context.MODE_PRIVATE);
    }

    private static PhoneTheme selected(Context context) {
        int mode = preferences(context).getInt("nightMode", SYSTEM.mode);
        for (PhoneTheme theme : values()) {
            if (theme.mode == mode) return theme;
        }
        return SYSTEM;
    }

    /** Called at attachment, before the activity resolves any themed resources. */
    static void attach(Activity activity, Context base) {
        PhoneTheme choice = selected(base);
        if (Build.VERSION.SDK_INT >= 31) {
            // Also picks up a choice made on Android 10 or 11 after a system upgrade.
            base.getSystemService(UiModeManager.class).setApplicationNightMode(choice.mode);
        } else if (choice != SYSTEM) {
            Configuration override = new Configuration();
            override.uiMode = choice.nightQualifier;
            activity.applyOverrideConfiguration(override);
        }
    }

    private Drawable preview(Context context) {
        if (this == SYSTEM) {
            ClipDrawable half = new ClipDrawable(DARK.preview(context), Gravity.RIGHT, ClipDrawable.HORIZONTAL);
            half.setLevel(5000);
            return new LayerDrawable(new Drawable[]{LIGHT.preview(context), half});
        }
        Configuration configuration = new Configuration();
        configuration.uiMode = nightQualifier;
        return context.createConfigurationContext(configuration).getDrawable(R.drawable.theme_preview);
    }

    static void showPicker(Activity activity) {
        PhoneTheme current = selected(activity);
        PhoneTheme[] choices = values();
        AlertDialog.Builder dialogBuilder = new AlertDialog.Builder(activity);
        var rows = new ArrayAdapter<PhoneTheme>(dialogBuilder.getContext(), R.layout.theme_choice, choices) {
            @Override public View getView(int position, View recycled, ViewGroup parent) {
                CheckedTextView row = (CheckedTextView) super.getView(position, recycled, parent);
                PhoneTheme choice = choices[position];
                row.setText(choice.label);
                row.setCompoundDrawablesRelativeWithIntrinsicBounds(choice.preview(getContext()), null, null, null);
                return row;
            }
        };
        dialogBuilder
                .setTitle("Theme")
                .setSingleChoiceItems(rows, current.ordinal(), (dialog, index) -> {
                    dialog.dismiss();
                    PhoneTheme choice = choices[index];
                    if (choice == current) return;
                    preferences(activity).edit().putInt("nightMode", choice.mode).apply();
                    if (Build.VERSION.SDK_INT >= 31) {
                        activity.getSystemService(UiModeManager.class).setApplicationNightMode(choice.mode);
                    } else {
                        activity.recreate();
                    }
                })
                .setNegativeButton(android.R.string.cancel, null)
                .show();
    }
}
