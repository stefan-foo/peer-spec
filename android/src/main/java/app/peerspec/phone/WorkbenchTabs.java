package app.peerspec.phone;

import android.content.Context;
import android.content.res.ColorStateList;
import android.graphics.Color;
import android.graphics.Typeface;
import android.graphics.drawable.Drawable;
import android.graphics.drawable.GradientDrawable;
import android.graphics.drawable.RippleDrawable;
import android.view.Gravity;
import android.widget.Button;
import android.widget.LinearLayout;

/** Presents the two paired-workbench destinations. The activity owns their routes and Back behavior. */
final class WorkbenchTabs extends LinearLayout {
    private static final int[][] SELECTION = {{android.R.attr.state_selected}, {}};

    private final Button specificationsTab;
    private final Button discussionsTab;

    WorkbenchTabs(Context context, Runnable specifications, Runnable discussions) {
        super(context);
        setOrientation(HORIZONTAL);
        setBaselineAligned(false);
        setPaddingRelative(dp(8), dp(4), dp(8), dp(4));
        ColorStateList ink = new ColorStateList(SELECTION, new int[]{
                context.getColor(R.color.phone_accent), context.getColor(R.color.phone_text_secondary)});
        specificationsTab = addTab("Specifications", R.drawable.nav_specifications, ink, specifications);
        discussionsTab = addTab("Discussions", R.drawable.nav_discussions, ink, discussions);
        select(false);
    }

    void select(boolean discussions) {
        specificationsTab.setSelected(!discussions);
        discussionsTab.setSelected(discussions);
    }

    void setNavigationEnabled(boolean enabled) {
        specificationsTab.setEnabled(enabled);
        discussionsTab.setEnabled(enabled);
        setAlpha(enabled ? 1f : 0.5f);
    }

    @Override protected void onMeasure(int widthMeasureSpec, int heightMeasureSpec) {
        if (MeasureSpec.getMode(widthMeasureSpec) != MeasureSpec.UNSPECIFIED) {
            int half = (MeasureSpec.getSize(widthMeasureSpec) - getPaddingLeft() - getPaddingRight()) / 2;
            boolean compact = !fits(specificationsTab, half) || !fits(discussionsTab, half);
            label(specificationsTab, compact ? "Specs" : "Specifications");
            label(discussionsTab, compact ? "Chats" : "Discussions");
        }
        super.onMeasure(widthMeasureSpec, heightMeasureSpec);
    }

    private boolean fits(Button tab, int slot) {
        LayoutParams frame = (LayoutParams) tab.getLayoutParams();
        int width = slot - frame.leftMargin - frame.rightMargin - tab.getPaddingLeft() - tab.getPaddingRight();
        return tab.getPaint().measureText(tab.getContentDescription().toString()) <= width;
    }

    private void label(Button tab, String text) {
        if (!text.contentEquals(tab.getText())) tab.setText(text);
    }

    private Button addTab(String label, int icon, ColorStateList ink, Runnable navigate) {
        Context context = getContext();
        Button tab = new Button(context, null, android.R.attr.borderlessButtonStyle);
        tab.setAllCaps(false);
        tab.setText(label);
        tab.setContentDescription(label);
        tab.setTooltipText(label);
        tab.setTextSize(13);
        tab.setTypeface(Typeface.create("sans-serif-medium", Typeface.NORMAL));
        tab.setTextColor(ink);
        tab.setSingleLine(false);
        tab.setIncludeFontPadding(false);
        tab.setGravity(Gravity.CENTER);
        tab.setMinHeight(dp(52));
        tab.setMinWidth(dp(48));
        tab.setPaddingRelative(dp(4), dp(5), dp(4), dp(5));
        tab.setCompoundDrawablePadding(dp(3));

        GradientDrawable indicator = new GradientDrawable();
        indicator.setCornerRadius(dp(20));
        indicator.setColor(new ColorStateList(SELECTION, new int[]{
                context.getColor(R.color.phone_accent_surface), Color.TRANSPARENT}));
        GradientDrawable mask = new GradientDrawable();
        mask.setCornerRadius(dp(20));
        mask.setColor(Color.WHITE);
        android.util.TypedValue highlight = new android.util.TypedValue();
        context.getTheme().resolveAttribute(android.R.attr.colorControlHighlight, highlight, true);
        tab.setBackground(new RippleDrawable(ColorStateList.valueOf(highlight.data), indicator, mask));
        Drawable glyph = context.getDrawable(icon).mutate();
        glyph.setTintList(ink);
        glyph.setBounds(0, 0, dp(20), dp(20));
        tab.setCompoundDrawables(null, glyph, null, null);
        tab.setOnClickListener(view -> navigate.run());
        LayoutParams position = new LayoutParams(0, LayoutParams.WRAP_CONTENT, 1f);
        position.setMargins(dp(2), 0, dp(2), 0);
        addView(tab, position);
        return tab;
    }

    private int dp(int value) {
        return Math.round(value * getResources().getDisplayMetrics().density);
    }
}
