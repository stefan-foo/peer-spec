package app.peerspec.phone;

import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.os.CancellationSignal;
import android.os.Handler;

import org.json.JSONObject;

import java.util.List;
import java.util.concurrent.LinkedBlockingQueue;
import java.util.concurrent.ThreadPoolExecutor;
import java.util.concurrent.TimeUnit;
import java.util.function.Consumer;

/** One serial, in-memory image transfer at a time. The caller owns the visible reader page. */
final class ReaderImages {
    interface Source {
        JSONObject read(String reference, String revision, int offset, CancellationSignal cancellation) throws Exception;
    }
    /** An authenticated server refusal is actionable without an automatic transport retry. */
    static final class Refused extends Exception {
        Refused(String message) { super(message); }
    }
    record Job(String reference, String revision, int width, int height, Consumer<Bitmap> display,
               Consumer<Exception> unavailable) {}
    private static final class Page {
        final Source source;
        final List<Job> jobs;
        final int pixelsPerImage;
        int remainingBytes = 2 * ReaderImageData.MAX_BYTES;
        int nextJob;
        Page(Source source, List<Job> jobs, int pixelsPerImage) {
            this.source = source;
            this.jobs = jobs;
            this.pixelsPerImage = pixelsPerImage;
        }
    }
    static final int INLINE_PIXELS = 262_144;
    static final int FILE_PIXELS = 2_097_152;
    private final ThreadPoolExecutor worker = new ThreadPoolExecutor(1, 1, 0L, TimeUnit.SECONDS,
            new LinkedBlockingQueue<>());
    private final Handler main;
    private Page page;
    private boolean started;
    private CancellationSignal activeRead;

    ReaderImages(Handler main) { this.main = main; }

    void show(Source source, List<Job> jobs, int pixelsPerImage) {
        clear();
        page = new Page(source, jobs, pixelsPerImage);
        dispatch();
    }

    void foreground(boolean visible) {
        started = visible;
        cancelRead();
        dispatch();
    }

    void clear() {
        cancelRead();
        page = null;
    }

    void dismiss(Source source) {
        // Dialog dismissal is posted. A new document may already own the transfer worker.
        if (page != null && page.source == source) clear();
    }

    private void cancelRead() {
        if (activeRead != null) activeRead.cancel();
        activeRead = null;
        worker.getQueue().clear();
    }

    void close() {
        clear();
        worker.shutdownNow();
    }

    private void dispatch() {
        if (!started || page == null || page.jobs.isEmpty()) return;
        Page target = page;
        CancellationSignal read = new CancellationSignal();
        activeRead = read;
        worker.execute(() -> load(target, read));
    }

    private void load(Page target, CancellationSignal read) {
        while (!read.isCanceled() && target.nextJob < target.jobs.size()) {
            Job job = target.jobs.get(target.nextJob);
            ReaderImageData data = null;
            Bitmap bitmap = null;
            Exception failure = null;
            try {
                if (target.remainingBytes <= 0) throw ReaderImageData.invalid();
                int offset = 0;
                do {
                    String pin = data == null ? job.revision() : data.header.revision();
                    JSONObject chunk = target.source.read(job.reference(), pin, offset, read);
                    if (read.isCanceled()) return;
                    ReaderImageData.Header header = new ReaderImageData.Header(string(chunk, "revision"),
                            string(chunk, "media_type"), integer(chunk, "width"), integer(chunk, "height"),
                            integer(chunk, "byte_length"));
                    if (data == null) data = new ReaderImageData(header, pin, target.remainingBytes);
                    Integer next = chunk.get("next_offset") == JSONObject.NULL ? null : integer(chunk, "next_offset");
                    data.append(header, integer(chunk, "offset"), string(chunk, "bytes"), next);
                    offset = data.offset();
                } while (offset < data.bytes.length && !read.isCanceled());
                if (read.isCanceled()) return;
                data.verifyComplete();
                bitmap = decode(data, job, target.pixelsPerImage);
            } catch (Exception error) {
                failure = error;
            }
            if (read.isCanceled()) return;
            if (data != null) target.remainingBytes -= data.header.length();
            target.nextJob++;
            Bitmap result = bitmap;
            Exception error = failure;
            main.post(() -> {
                if (target != page) return;
                if (error == null) job.display().accept(result);
                else job.unavailable().accept(error);
            });
        }
    }

    private static int integer(JSONObject chunk, String key) throws Exception {
        Object raw = chunk.get(key);
        if (!(raw instanceof Integer || raw instanceof Long)) throw ReaderImageData.invalid();
        long value = ((Number) raw).longValue();
        if (value < 0 || value > Integer.MAX_VALUE) throw ReaderImageData.invalid();
        return (int) value;
    }

    private static String string(JSONObject chunk, String key) throws Exception {
        Object raw = chunk.get(key);
        if (!(raw instanceof String text)) throw ReaderImageData.invalid();
        return text;
    }

    private static Bitmap decode(ReaderImageData data, Job job, int maxPixels) throws Exception {
        BitmapFactory.Options options = new BitmapFactory.Options();
        options.inJustDecodeBounds = true;
        BitmapFactory.decodeByteArray(data.bytes, 0, data.bytes.length, options);
        if (options.outWidth != data.header.width() || options.outHeight != data.header.height()
                || !data.header.mediaType().equals(options.outMimeType)) throw ReaderImageData.invalid();
        options.inJustDecodeBounds = false;
        options.inPreferredConfig = Bitmap.Config.ARGB_8888;
        options.inPreferredColorSpace = android.graphics.ColorSpace.get(android.graphics.ColorSpace.Named.SRGB);
        options.inSampleSize = ReaderImageData.sample(options.outWidth, options.outHeight,
                job.width(), job.height(), maxPixels);
        Bitmap bitmap = BitmapFactory.decodeByteArray(data.bytes, 0, data.bytes.length, options);
        if (bitmap == null) throw ReaderImageData.invalid();
        if ((long) bitmap.getWidth() * bitmap.getHeight() > maxPixels
                || bitmap.getAllocationByteCount() > maxPixels * 4) {
            bitmap.recycle();
            throw ReaderImageData.invalid();
        }
        return bitmap;
    }
}
