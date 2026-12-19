package app.peerspec.phone;

import android.graphics.Bitmap;
import android.graphics.Canvas;
import android.graphics.ColorFilter;
import android.graphics.Paint;
import android.graphics.PixelFormat;
import android.graphics.RectF;
import android.graphics.drawable.Drawable;
import android.os.Build;
import android.text.Spannable;
import android.text.SpannableStringBuilder;
import android.text.TextPaint;
import android.text.TextUtils;
import android.text.style.ImageSpan;
import android.widget.TextView;

import java.util.ArrayList;
import java.util.List;

/** Fixed-size inline regions let a thumbnail arrive without moving the reading or selection position. */
final class InlineImagePreview extends Drawable {
    private final String alt;
    private final TextPaint paint;
    private Bitmap image;
    private boolean unavailable;

    private InlineImagePreview(TextView view, String alt, int width, int height) {
        this.alt = alt;
        paint = new TextPaint(view.getPaint());
        paint.setColor(view.getCurrentTextColor());
        paint.setFlags(Paint.ANTI_ALIAS_FLAG | Paint.FILTER_BITMAP_FLAG);
        setBounds(0, 0, width, height);
    }

    static List<ReaderImages.Job> bind(TextView view, CharSequence rendered, ReaderImageMarkup.Document doc,
                                        int width, int height) {
        SpannableStringBuilder text = new SpannableStringBuilder(rendered);
        List<ReaderImages.Job> jobs = new ArrayList<>();
        int cursor = 0;
        for (ReaderImageMarkup.Asset asset : doc.assets()) {
            int start = TextUtils.indexOf(text, asset.marker(), cursor);
            if (start < 0) continue;
            text.replace(start, start + asset.marker().length(), asset.label());
            cursor = start + asset.label().length();
            InlineImagePreview preview = new InlineImagePreview(view, asset.label(), width, height);
            ImageSpan span = new ImageSpan(preview);
            if (Build.VERSION.SDK_INT >= 30) span.setContentDescription(asset.label());
            text.setSpan(span, start, cursor, Spannable.SPAN_EXCLUSIVE_EXCLUSIVE);
            jobs.add(new ReaderImages.Job(asset.path(), asset.revision(), width, height,
                    bitmap -> { preview.image = bitmap; view.invalidate(); },
                    error -> {
                        preview.unavailable = true;
                        if (Build.VERSION.SDK_INT >= 30) span.setContentDescription(preview.fallback());
                        view.invalidate();
                    }));
        }
        view.setText(text, TextView.BufferType.SPANNABLE);
        return jobs;
    }

    private String fallback() {
        return unavailable ? alt + " (preview unavailable)" : alt;
    }

    @Override public void draw(Canvas canvas) {
        int w = getBounds().width(), h = getBounds().height();
        if (image != null) {
            float scale = Math.min((float) w / image.getWidth(), (float) h / image.getHeight());
            float x = (w - scale * image.getWidth()) / 2, y = (h - scale * image.getHeight()) / 2;
            canvas.drawBitmap(image, null, new RectF(x, y, w - x, h - y), paint);
        } else {
            String line = TextUtils.ellipsize(fallback(), paint, w, TextUtils.TruncateAt.END).toString();
            canvas.drawText(line, 0, (h - paint.ascent() - paint.descent()) / 2, paint);
        }
    }

    @Override public void setAlpha(int alpha) { paint.setAlpha(alpha); }
    @Override public void setColorFilter(ColorFilter colorFilter) { paint.setColorFilter(colorFilter); }
    @Override public int getOpacity() { return PixelFormat.TRANSLUCENT; }
}
