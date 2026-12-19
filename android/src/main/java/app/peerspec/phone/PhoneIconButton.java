package app.peerspec.phone;

import android.animation.ValueAnimator;
import android.content.Context;
import android.graphics.Canvas;
import android.graphics.Paint;
import android.graphics.Path;
import android.os.SystemClock;
import android.util.TypedValue;
import android.widget.ImageButton;

/** A 48dp platform button with a 20dp line icon. The computer icon can show live connection state. */
final class PhoneIconButton extends ImageButton {
    enum Kind { BACK, COMPUTER, ADD_COMPUTER, OUTLINE, DISCUSS, SEND, DICTATE, CANCEL, STOP, NEW_CHAT, FILE, FOLDER, CHEVRON, SEARCH, MORE, SCAN, REFRESH, THEME, LATEST, ATTACH, WORK }

    private final Kind kind;
    private final int ink;
    private final Paint pen = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Path path = new Path();
    private int indicator;
    private MainActivity.Connection connection;

    PhoneIconButton(Context context, Kind kind, String description, int ink) {
        super(context);
        this.kind = kind;
        this.ink = ink;
        TypedValue ripple = new TypedValue();
        if (context.getTheme().resolveAttribute(android.R.attr.selectableItemBackgroundBorderless, ripple, true)) {
            setBackgroundResource(ripple.resourceId);
        }
        int target = Math.round(48 * getResources().getDisplayMetrics().density);
        setMinimumWidth(target);
        setMinimumHeight(target);
        setPadding(0, 0, 0, 0);
        setFocusable(true);
        setContentDescription(description);
        setTooltipText(description);
        pen.setStrokeCap(Paint.Cap.ROUND);
        pen.setStrokeJoin(Paint.Join.ROUND);
    }

    void setIndicator(MainActivity.Connection state, int color, String label) {
        if (connection == state && indicator == color) return;
        this.indicator = color;
        this.connection = state;
        setContentDescription(label);
        setTooltipText(label);
        invalidate();
    }

    @Override
    protected void onDraw(Canvas canvas) {
        super.onDraw(canvas);
        float unit = getResources().getDisplayMetrics().density * (20f / 24f);
        int saved = canvas.save();
        canvas.translate((getWidth() - 24 * unit) / 2, (getHeight() - 24 * unit) / 2);
        canvas.scale(unit, unit);
        pen.setColor(ink);
        pen.setAlpha(isEnabled() ? 255 : 110);
        pen.setStyle(Paint.Style.STROKE);
        pen.setStrokeWidth(1.8f);
        switch (kind) {
            case DICTATE:
                canvas.drawRoundRect(9, 3, 15, 14, 3, 3, pen);
                canvas.drawArc(5.5f, 5.5f, 18.5f, 18.5f, 0, 180, false, pen);
                line(canvas, 12, 18.5f, 12, 21);
                line(canvas, 9, 21, 15, 21);
                break;
            case CANCEL:
                line(canvas, 6, 6, 18, 18);
                line(canvas, 18, 6, 6, 18);
                break;
            case STOP:
                pen.setStyle(Paint.Style.FILL);
                canvas.drawRoundRect(6, 6, 18, 18, 1.5f, 1.5f, pen);
                break;
            case BACK:
                line(canvas, 19, 12, 5, 12);
                polyline(canvas, 11, 6, 5, 12, 11, 18);
                break;
            case LATEST:
                line(canvas, 12, 3, 12, 16);
                polyline(canvas, 6, 10, 12, 16, 18, 10);
                polyline(canvas, 6, 15, 12, 21, 18, 15);
                break;
            case ATTACH:
                line(canvas, 4, 12, 20, 12);
                line(canvas, 12, 4, 12, 20);
                break;
            case WORK:
                polyline(canvas, 2, 12, 6, 12, 9, 4);
                polyline(canvas, 9, 4, 14, 20, 17, 12);
                line(canvas, 17, 12, 22, 12);
                break;
            case COMPUTER:
                canvas.drawRoundRect(2.5f, 4, 21, 16.5f, 2, 2, pen);
                line(canvas, 11.75f, 17, 11.75f, 20);
                line(canvas, 7.5f, 20, 15.5f, 20);
                if (connection != null) {
                    pen.setColor(indicator);
                    switch (connection) {
                        case ONLINE -> polyline(canvas, 7.75f, 10, 10.5f, 12.75f, 16, 7.5f);
                        case IDLE -> line(canvas, 8, 10.25f, 15.5f, 10.25f);
                        case ERROR -> {
                            line(canvas, 11.75f, 7.25f, 11.75f, 10.5f);
                            canvas.drawPoint(11.75f, 13.25f, pen);
                        }
                        case CONNECTING -> {
                            boolean animate = ValueAnimator.areAnimatorsEnabled();
                            float angle = animate ? (SystemClock.uptimeMillis() % 1200L) * .3f : -90;
                            canvas.drawArc(8.5f, 7, 15, 13.5f, angle, 245, false, pen);
                            if (animate && isShown()) postInvalidateOnAnimation();
                        }
                    }
                }
                break;
            case ADD_COMPUTER:
                canvas.drawRoundRect(2.5f, 4, 17.5f, 16.5f, 2, 2, pen);
                line(canvas, 10, 17, 10, 20);
                line(canvas, 6, 20, 14, 20);
                line(canvas, 20, 14, 20, 22);
                line(canvas, 16, 18, 24, 18);
                break;
            case OUTLINE:
                for (int y = 6; y <= 18; y += 6) {
                    line(canvas, 4, y, 5, y);
                    line(canvas, 9, y, y == 18 ? 16 : 20, y);
                }
                break;
            case DISCUSS:
            case NEW_CHAT:
                path.reset();
                path.moveTo(7, 18); path.lineTo(3.5f, 21); path.lineTo(3.5f, 7);
                path.quadTo(3.5f, 4, 6.5f, 4); path.lineTo(17.5f, 4);
                path.quadTo(21, 4, 21, 7); path.lineTo(21, 15);
                path.quadTo(21, 18, 17.5f, 18); path.close();
                canvas.drawPath(path, pen);
                line(canvas, 8.5f, 11, 15.5f, 11);
                if (kind == Kind.NEW_CHAT) line(canvas, 12, 7.5f, 12, 14.5f);
                break;
            case SEND:
                line(canvas, 12, 20, 12, 4);
                polyline(canvas, 5.5f, 10.5f, 12, 4, 18.5f, 10.5f);
                break;
            case FOLDER:
                path.reset();
                path.moveTo(3, 18);
                path.lineTo(3, 5);
                path.lineTo(9, 5);
                path.lineTo(12, 8);
                path.lineTo(20, 8);
                if (isSelected()) {
                    path.lineTo(20, 11);
                    path.moveTo(3, 18);
                    path.lineTo(6, 11);
                    path.lineTo(22, 11);
                    path.lineTo(19, 18);
                } else {
                    path.lineTo(20, 18);
                }
                path.lineTo(3, 18);
                canvas.drawPath(path, pen);
                break;
            case FILE:
                path.reset(); path.moveTo(5, 3); path.lineTo(14, 3); path.lineTo(19, 8);
                path.lineTo(19, 21); path.lineTo(5, 21); path.close(); canvas.drawPath(path, pen);
                polyline(canvas, 14, 3, 14, 8, 19, 8);
                line(canvas, 8, 12, 15, 12); line(canvas, 8, 16, 13, 16);
                break;
            case CHEVRON:
                polyline(canvas, 9, 6, 15, 12, 9, 18);
                break;
            case SEARCH:
                canvas.drawCircle(10.5f, 10.5f, 6.5f, pen);
                line(canvas, 15.5f, 15.5f, 20.5f, 20.5f);
                break;
            case MORE:
                pen.setStyle(Paint.Style.FILL);
                for (int y = 5; y <= 19; y += 7) canvas.drawCircle(12, y, 1.6f, pen);
                break;
            case SCAN:
                line(canvas, 3, 9, 3, 4); line(canvas, 3, 4, 8, 4);
                line(canvas, 16, 4, 21, 4); line(canvas, 21, 4, 21, 9);
                line(canvas, 3, 15, 3, 20); line(canvas, 3, 20, 8, 20);
                line(canvas, 16, 20, 21, 20); line(canvas, 21, 20, 21, 15);
                canvas.drawRoundRect(9, 9, 15, 15, 1, 1, pen);
                break;
            case REFRESH:
                canvas.drawArc(4.5f, 4.5f, 19.5f, 19.5f, 42, 278, false, pen);
                polyline(canvas, 19, 3.5f, 19, 8.5f, 14, 8.5f);
                break;
            case THEME:
                canvas.drawCircle(12, 12, 8.5f, pen);
                pen.setStyle(Paint.Style.FILL);
                canvas.drawArc(3.5f, 3.5f, 20.5f, 20.5f, 90, 180, true, pen);
                break;
        }
        canvas.restoreToCount(saved);
    }

    private void line(Canvas canvas, float x1, float y1, float x2, float y2) {
        canvas.drawLine(x1, y1, x2, y2, pen);
    }

    private void polyline(Canvas canvas, float x1, float y1, float x2, float y2, float x3, float y3) {
        path.reset();
        path.moveTo(x1, y1);
        path.lineTo(x2, y2);
        path.lineTo(x3, y3);
        canvas.drawPath(path, pen);
    }
}
