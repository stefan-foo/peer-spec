package app.peerspec.phone;

import android.content.Context;
import android.content.res.ColorStateList;
import android.graphics.drawable.GradientDrawable;
import android.text.TextUtils;
import android.util.TypedValue;
import android.view.Gravity;
import android.view.View;
import android.widget.LinearLayout;
import android.widget.Switch;
import android.widget.TextView;

/** A native settings group shared by the connection chooser and the active session. */
final class ConnectionGroup extends LinearLayout {
    ConnectionGroup(Context context) {
        super(context);
        setOrientation(VERTICAL);
        GradientDrawable surface = new GradientDrawable();
        surface.setCornerRadius(dp(22));
        surface.setColor(context.getColor(R.color.phone_pill));
        setBackground(surface);
        setClipToOutline(true);
        GradientDrawable divider = new GradientDrawable();
        divider.setColor((context.getColor(R.color.phone_text_secondary) & 0x00ffffff) | 0x32000000);
        divider.setSize(-1, Math.max(1, dp(1)));
        setDividerDrawable(divider);
        setShowDividers(SHOW_DIVIDER_MIDDLE);
    }

    TextView device(String name, String status, boolean connected, String toggleDescription,
            Runnable toggle, String detailsDescription, View.OnClickListener details) {
        Context context = getContext();
        LinearLayout device = new LinearLayout(context);
        device.setBaselineAligned(false);
        device.setGravity(Gravity.CENTER_VERTICAL);
        device.setPaddingRelative(0, 0, dp(12), 0);
        Row body = new Row(PhoneIconButton.Kind.COMPUTER, name, status);
        if (details != null) {
            body.setOnClickListener(details);
            body.setContentDescription(detailsDescription);
            body.setTooltipText(detailsDescription);
            body.setAccessibilityDelegate(new View.AccessibilityDelegate() {
                @Override public void onInitializeAccessibilityNodeInfo(View host,
                        android.view.accessibility.AccessibilityNodeInfo info) {
                    super.onInitializeAccessibilityNodeInfo(host, info);
                    info.setClassName(android.widget.Button.class.getName());
                    String deviceState = name + ", " + body.subtitle.getText();
                    if (android.os.Build.VERSION.SDK_INT >= 30) info.setStateDescription(deviceState);
                    else info.setContentDescription(detailsDescription + ", " + deviceState);
                }
            });
        }
        device.addView(body, new LayoutParams(0, -2, 1f));

        Switch control = new Switch(context);
        control.setMinimumWidth(dp(48));
        control.setMinimumHeight(dp(48));
        control.setGravity(Gravity.CENTER);
        control.setChecked(connected);
        control.setEnabled(toggle != null);
        control.setContentDescription(toggleDescription);
        int accent = context.getColor(R.color.phone_accent);
        int muted = context.getColor(R.color.phone_text_secondary);
        int[][] states = { {android.R.attr.state_checked}, {} };
        control.setThumbTintList(new ColorStateList(states, new int[]{accent, muted}));
        control.setTrackTintList(new ColorStateList(states, new int[]{
                (accent & 0x00ffffff) | 0x66000000, (muted & 0x00ffffff) | 0x55000000 }));
        if (toggle != null) control.setOnCheckedChangeListener((button, requested) -> {
            if (requested == connected) return;
            // The network operation owns the session state until it succeeds.
            button.setChecked(connected);
            toggle.run();
        });
        device.addView(control, new LayoutParams(-2, -2));
        addView(device, new LayoutParams(-1, -2));
        return body.subtitle;
    }

    void action(PhoneIconButton.Kind kind, String label, Runnable action) {
        addRow(kind, label, v -> action.run());
    }

    Row addRow(PhoneIconButton.Kind kind, String label, View.OnClickListener listener) {
        return addRow(kind, label, null, listener);
    }

    Row addRow(PhoneIconButton.Kind kind, String label, String detail, View.OnClickListener listener) {
        Row row = new Row(kind, label, detail);
        if (detail != null) row.setContentDescription(label + ", " + detail);
        row.setOnClickListener(listener);
        addView(row, new LayoutParams(-1, -2));
        return row;
    }

    final class Row extends LinearLayout {
        private final TextView title;
        private final TextView subtitle;

        private Row(PhoneIconButton.Kind kind, String label, String status) {
            super(ConnectionGroup.this.getContext());
            Context context = getContext();
            setGravity(Gravity.CENTER_VERTICAL);
            setBaselineAligned(false);
            setMinimumHeight(dp(status == null ? 54 : 70));
            setPaddingRelative(dp(6), dp(9), dp(12), dp(9));
            TypedValue ripple = new TypedValue();
            if (context.getTheme().resolveAttribute(android.R.attr.selectableItemBackground, ripple, true)) {
                setBackgroundResource(ripple.resourceId);
            }
            PhoneIconButton icon = new PhoneIconButton(context, kind, null, context.getColor(R.color.phone_text));
            icon.setClickable(false);
            icon.setFocusable(false);
            icon.setImportantForAccessibility(View.IMPORTANT_FOR_ACCESSIBILITY_NO);
            addView(icon, new LayoutParams(dp(40), dp(32)));
            LinearLayout copy = new LinearLayout(context);
            copy.setOrientation(VERTICAL);
            copy.setPaddingRelative(dp(4), 0, 0, 0);
            addView(copy, new LayoutParams(0, -2, 1f));
            title = new TextView(context);
            title.setTextSize(16);
            title.setTextColor(context.getColor(R.color.phone_text));
            title.setMaxLines(2);
            title.setEllipsize(TextUtils.TruncateAt.END);
            copy.addView(title);
            setLabel(label);
            if (status == null) {
                subtitle = null;
            } else {
                subtitle = new TextView(context);
                subtitle.setTextSize(14);
                subtitle.setTextColor(context.getColor(R.color.phone_text_secondary));
                subtitle.setPadding(0, dp(2), 0, 0);
                subtitle.setText(status);
                copy.addView(subtitle);
            }
        }

        void setLabel(String label) {
            title.setText(label);
            setContentDescription(label);
        }
    }

    private int dp(int value) {
        return Math.round(value * getResources().getDisplayMetrics().density);
    }
}
