package app.peerspec.phone;

import android.content.Context;
import android.content.res.ColorStateList;
import android.animation.ValueAnimator;
import android.graphics.Canvas;
import android.graphics.Color;
import android.graphics.ColorFilter;
import android.graphics.Paint;
import android.graphics.PixelFormat;
import android.graphics.drawable.Drawable;
import android.graphics.drawable.GradientDrawable;
import android.graphics.drawable.InsetDrawable;
import android.graphics.drawable.RippleDrawable;
import android.view.Gravity;
import android.view.View;
import android.widget.Button;
import android.widget.LinearLayout;
import android.widget.TextView;

/** Shows either the composer tools or the recording controls, wrapping the actions at large text sizes. */
final class ComposerFooter extends LinearLayout {
    private final LinearLayout options;
    private final LinearLayout recipient;
    private final Button model;
    private final PhoneIconButton attach;
    private final LinearLayout recordingActions;
    private final TextView status;
    private final PhoneIconButton stop;
    private final VoiceLevel level;

    ComposerFooter(Context context, PhoneIconButton attach, PhoneIconButton microphone, Button model, Button mode, PhoneIconButton send,
            PhoneIconButton cancel, PhoneIconButton stop) {
        super(context);
        this.stop = stop;
        this.model = model;
        this.attach = attach;
        setGravity(Gravity.END | Gravity.CENTER_VERTICAL);
        setBaselineAligned(false);
        options = row(context);
        recipient = row(context);
        int target = microphone.getMinimumWidth();
        options.addView(attach, target, target);
        options.addView(microphone, target, target);
        options.addView(model, LayoutParams.WRAP_CONTENT, LayoutParams.WRAP_CONTENT);
        recipient.addView(mode, LayoutParams.WRAP_CONTENT, LayoutParams.WRAP_CONTENT);
        recipient.addView(send, target, target);
        addView(options, new LayoutParams(0, LayoutParams.WRAP_CONTENT, 1f));
        addView(recipient, LayoutParams.WRAP_CONTENT, LayoutParams.WRAP_CONTENT);
        status = new TextView(context);
        status.setTextSize(14);
        status.setMinHeight(target);
        status.setGravity(Gravity.CENTER_VERTICAL | Gravity.START);
        status.setTextColor(context.getColor(R.color.phone_text));
        status.setPaddingRelative(dp(10), 0, dp(6), 0);
        status.setAccessibilityLiveRegion(ACCESSIBILITY_LIVE_REGION_POLITE);
        level = new VoiceLevel(context.getColor(R.color.phone_accent), dp(28), dp(20));
        status.setCompoundDrawablesRelative(level, null, null, null);
        status.setCompoundDrawablePadding(dp(8));
        addView(status, new LayoutParams(0, LayoutParams.WRAP_CONTENT, 1f));
        recordingActions = row(context);
        recordingActions.addView(cancel, target, target);
        recordingActions.addView(stop, target, target);
        addView(recordingActions, LayoutParams.WRAP_CONTENT, LayoutParams.WRAP_CONTENT);
        status.setVisibility(GONE);
        recordingActions.setVisibility(GONE);
        boolean rtl = getResources().getConfiguration().getLayoutDirection() == LAYOUT_DIRECTION_RTL;
        int neutral = context.getColor(R.color.phone_pill);
        pill(mode, ColorStateList.valueOf(neutral), !rtl, rtl);
        ColorStateList sendFill = new ColorStateList(
                new int[][]{new int[]{android.R.attr.state_enabled}, new int[0]},
                new int[]{context.getColor(R.color.phone_accent), context.getColor(R.color.phone_text_secondary)});
        pill(send, sendFill, rtl, !rtl);
        pill(stop, ColorStateList.valueOf(context.getColor(R.color.phone_accent_surface)), true, true);
        mode.setPaddingRelative(dp(12), 0, dp(9), 0);
        for (Button choice : new Button[]{model, mode}) {
            choice.setCompoundDrawablesRelativeWithIntrinsicBounds(0, 0, R.drawable.composer_expand, 0);
            choice.setCompoundDrawablePadding(dp(4));
        }
        mode.setGravity(Gravity.CENTER);
        model.setGravity(Gravity.CENTER);
    }

    void showDictation(ComposerDictation.Phase phase) {
        boolean active = phase != ComposerDictation.Phase.IDLE;
        boolean entering = active && status.getVisibility() == GONE;
        options.setVisibility(active ? GONE : VISIBLE);
        recipient.setVisibility(active ? GONE : VISIBLE);
        status.setVisibility(active ? VISIBLE : GONE);
        recordingActions.setVisibility(active ? VISIBLE : GONE);
        if (!active) return;
        status.setText(switch (phase) {
            case STARTING -> "Starting mic…";
            case LISTENING -> "Listening";
            case FINISHING -> "Finishing…";
            default -> throw new IllegalStateException("Unexpected dictation phase " + phase);
        });
        level.reset();
        if (entering && ValueAnimator.areAnimatorsEnabled()) {
            status.setAlpha(0.7f);
            status.animate().alpha(1f).setDuration(140).start();
        }
        stop.setEnabled(phase == ComposerDictation.Phase.LISTENING);
    }

    void showSoundLevel(float rms) {
        if (ValueAnimator.areAnimatorsEnabled()) level.addSample(rms);
    }

    private int dp(int value) {
        return Math.round(getResources().getDisplayMetrics().density * value);
    }

    private static LinearLayout row(Context context) {
        LinearLayout row = new LinearLayout(context);
        row.setGravity(Gravity.CENTER_VERTICAL);
        row.setBaselineAligned(false);
        return row;
    }

    private void pill(View view, ColorStateList fill, boolean roundLeft, boolean roundRight) {
        GradientDrawable shape = new GradientDrawable();
        shape.setColor(fill);
        float left = roundLeft ? dp(24) : 0;
        float right = roundRight ? dp(24) : 0;
        shape.setCornerRadii(new float[]{left, left, right, right, right, right, left, left});
        int inset = dp(6);
        view.setBackground(new InsetDrawable(new RippleDrawable(ColorStateList.valueOf(
                Color.argb(38, 128, 128, 128)), shape, null), 0, inset, 0, inset));
    }

    @Override protected void onMeasure(int widthSpec, int heightSpec) {
        int width = MeasureSpec.getSize(widthSpec) - getPaddingLeft() - getPaddingRight();
        int natural = MeasureSpec.makeMeasureSpec(0, MeasureSpec.UNSPECIFIED);
        View leading = status.getVisibility() == VISIBLE ? status : options;
        View trailing = status.getVisibility() == VISIBLE ? recordingActions : recipient;
        trailing.measure(natural, natural);
        boolean bounded = MeasureSpec.getMode(widthSpec) != MeasureSpec.UNSPECIFIED;
        if (leading == options) {
            int icons = dp(48) * (attach.getVisibility() == GONE ? 1 : 2);
            int room = width - icons - trailing.getMeasuredWidth();
            int limit = bounded && room < dp(104) ? Math.max(dp(48), width - icons) : Math.min(room, dp(156));
            if (!bounded) limit = dp(156);
            if (model.getMaxWidth() != limit) model.setMaxWidth(limit);
        }
        leading.measure(natural, natural);
        boolean wrap = bounded && leading.getMeasuredWidth() + trailing.getMeasuredWidth() > width;
        setOrientation(wrap ? VERTICAL : HORIZONTAL);
        LayoutParams optionSize = (LayoutParams) leading.getLayoutParams();
        optionSize.width = wrap ? LayoutParams.MATCH_PARENT : 0;
        optionSize.weight = wrap ? 0f : 1f;
        super.onMeasure(widthSpec, heightSpec);
    }

    /** The last five volume samples reported by Android. Silence and absent samples stay still. */
    private static final class VoiceLevel extends Drawable {
        private final Paint paint = new Paint(Paint.ANTI_ALIAS_FLAG);
        private final float[] samples = new float[5];

        VoiceLevel(int color, int width, int height) {
            setBounds(0, 0, width, height);
            paint.setColor(color);
            paint.setStrokeCap(Paint.Cap.ROUND);
            paint.setStrokeWidth(width / 10f);
        }

        void reset() {
            java.util.Arrays.fill(samples, 0f);
            invalidateSelf();
        }

        void addSample(float rms) {
            if (!Float.isFinite(rms)) return;
            System.arraycopy(samples, 1, samples, 0, samples.length - 1);
            samples[samples.length - 1] = Math.max(0f, Math.min(1f, rms / 10f));
            invalidateSelf();
        }

        @Override public void draw(Canvas canvas) {
            float step = getBounds().width() / (float) samples.length;
            float center = getBounds().exactCenterY();
            for (int i = 0; i < samples.length; i++) {
                float x = getBounds().left + (i + 0.5f) * step;
                float half = getBounds().height() * (0.06f + 0.36f * samples[i]);
                canvas.drawLine(x, center - half, x, center + half, paint);
            }
        }

        @Override public void setAlpha(int alpha) { paint.setAlpha(alpha); }
        @Override public void setColorFilter(ColorFilter filter) { paint.setColorFilter(filter); }
        @Override public int getOpacity() { return PixelFormat.TRANSLUCENT; }
    }
}
