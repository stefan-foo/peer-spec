package app.peerspec.phone;

import android.content.Context;
import android.content.res.ColorStateList;
import android.graphics.Color;
import android.graphics.drawable.Drawable;
import android.graphics.drawable.GradientDrawable;
import android.graphics.drawable.LayerDrawable;
import android.graphics.drawable.RippleDrawable;
import android.view.Gravity;
import android.widget.ImageButton;
import android.widget.LinearLayout;

/** Workbench destinations and the paired computer switcher. The activity owns routes and Back. */
final class WorkbenchTabs extends LinearLayout {
    private static final int[][] SELECTION = {{android.R.attr.state_selected}, {}};

    private final ImageButton specificationsTab;
    private final ImageButton discussionsTab;
    private final ImageButton computers;

    WorkbenchTabs(Context context, Runnable specifications, Runnable discussions, Runnable switchComputer) {
        super(context);
        setOrientation(HORIZONTAL);
        setBaselineAligned(false);
        setPaddingRelative(dp(8), dp(4), dp(8), dp(4));
        ColorStateList ink = new ColorStateList(SELECTION, new int[]{
                context.getColor(R.color.phone_accent), context.getColor(R.color.phone_text_secondary)});
        specificationsTab = addTab("Specifications", R.drawable.nav_specifications, ink, specifications);
        discussionsTab = addTab("Discussions", R.drawable.nav_discussions, ink, discussions);
        computers = addTab("Computers", R.drawable.nav_computers, ink, switchComputer);
        showComputers(false);
        select(false);
    }

    void showComputers(boolean visible) {
        computers.setVisibility(visible ? VISIBLE : GONE);
    }

    void select(boolean discussions) {
        specificationsTab.setSelected(!discussions);
        discussionsTab.setSelected(discussions);
    }

    void setNavigationEnabled(boolean enabled) {
        specificationsTab.setEnabled(enabled);
        discussionsTab.setEnabled(enabled);
        computers.setEnabled(enabled);
        setAlpha(enabled ? 1f : 0.5f);
    }

    private ImageButton addTab(String label, int icon, ColorStateList ink, Runnable navigate) {
        Context context = getContext();
        ImageButton tab = new ImageButton(context);
        tab.setContentDescription(label);
        tab.setTooltipText(label);
        tab.setScaleType(android.widget.ImageView.ScaleType.FIT_CENTER);
        tab.setPadding(0, dp(12), 0, dp(12));
        tab.setImageResource(icon);
        tab.setImageTintList(ink);

        GradientDrawable indicator = new GradientDrawable();
        indicator.setCornerRadius(dp(20));
        indicator.setColor(new ColorStateList(SELECTION, new int[]{
                context.getColor(R.color.phone_accent_surface), Color.TRANSPARENT}));
        GradientDrawable mask = new GradientDrawable();
        mask.setCornerRadius(dp(20));
        mask.setColor(Color.WHITE);
        android.util.TypedValue highlight = new android.util.TypedValue();
        context.getTheme().resolveAttribute(android.R.attr.colorControlHighlight, highlight, true);
        LayerDrawable background = new LayerDrawable(new Drawable[]{
                new RippleDrawable(ColorStateList.valueOf(highlight.data), indicator, mask)});
        background.setLayerSize(0, dp(64), dp(36));
        background.setLayerGravity(0, Gravity.CENTER);
        tab.setBackground(background);
        tab.setOnClickListener(view -> navigate.run());
        LayoutParams position = new LayoutParams(0, dp(48), 1f);
        position.setMargins(dp(2), 0, dp(2), 0);
        addView(tab, position);
        return tab;
    }

    private int dp(int value) {
        return Math.round(value * getResources().getDisplayMetrics().density);
    }
}
