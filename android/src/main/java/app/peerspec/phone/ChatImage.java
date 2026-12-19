package app.peerspec.phone;

import android.graphics.Bitmap;
import android.graphics.ColorSpace;
import android.graphics.ImageDecoder;

import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.nio.ByteBuffer;

/** A single private, metadata-free copy of a selected picture. The draft and retries use these exact bytes. */
record ChatImage(byte[] bytes, String revision, Bitmap thumbnail) implements ChatAttachment {
    // The desktop's inline attachment limit is 5 MiB after base64 encoding.
    static final int MAX_ENCODED_FILE = 3 * 5 * 1024 * 1024 / 4;

    @Override public String name() { return null; }

    static ChatImage prepare(InputStream source) throws IOException {
        return prepare(ChatAttachment.read(source, ReaderImageData.MAX_BYTES));
    }

    static ChatImage prepare(byte[] selected) throws IOException {
        if (selected.length > ReaderImageData.MAX_BYTES) throw new ImageDrafts.Rejected("Choose a photo up to 8 MiB.");
        // Decode with EXIF orientation applied, then re-encode pixels only. Never forward the
        // provider URI, original name, camera metadata or location to the PC.
        byte[] copy = encode(selected, 2048);
        // Even a noisy 940px square RGBA bitmap fits the desktop budget without losing transparency.
        if (copy == null) copy = encode(selected, 940);
        if (copy == null) throw ReaderImageData.invalid();
        return preview(copy, ChatAttachment.digest(copy));
    }

    static ChatImage restore(InputStream source, String expected) throws IOException {
        byte[] stored = ChatAttachment.read(source, MAX_ENCODED_FILE);
        if (!ChatAttachment.digest(stored).equals(expected)) throw ReaderImageData.invalid();
        return preview(stored, expected);
    }

    Bitmap preview() throws IOException {
        return decode(bytes, 1440);
    }

    private static Bitmap decode(byte[] bytes, int longestSide) throws IOException {
        return ImageDecoder.decodeBitmap(ImageDecoder.createSource(ByteBuffer.wrap(bytes)), (decoder, info, source) -> {
            int w = info.getSize().getWidth(), h = info.getSize().getHeight();
            String type = info.getMimeType();
            if (!ReaderImageData.validDimensions(w, h) || w > 8000 || h > 8000 || info.isAnimated()
                    || !("image/png".equals(type) || "image/jpeg".equals(type) || "image/webp".equals(type))) {
                throw new IllegalArgumentException("Unsupported picture");
            }
            decoder.setAllocator(ImageDecoder.ALLOCATOR_SOFTWARE);
            decoder.setTargetColorSpace(ColorSpace.get(ColorSpace.Named.SRGB));
            int side = Math.max(w, h);
            if (side > longestSide) {
                decoder.setTargetSize(Math.max(1, w * longestSide / side), Math.max(1, h * longestSide / side));
            }
        });
    }

    /** The bitmap encoder can generate a large PNG from a compact source. Stop retaining bytes
     * once we know we must retry at a smaller size. */
    private static final class EncodedImage extends ByteArrayOutputStream {
        private boolean oversized;

        @Override public void write(byte[] bytes, int offset, int length) {
            if (length > MAX_ENCODED_FILE - size()) oversized = true;
            if (!oversized) super.write(bytes, offset, length);
        }

        @Override public void write(int value) {
            if (size() == MAX_ENCODED_FILE) oversized = true;
            if (!oversized) super.write(value);
        }
    }

    /** Returns null for a valid image whose encoded representation exceeds the PC limit. */
    private static byte[] encode(byte[] selected, int size) throws IOException {
        Bitmap picture = decode(selected, size);
        EncodedImage output = new EncodedImage();
        try {
            Bitmap.CompressFormat format = picture.hasAlpha() ? Bitmap.CompressFormat.PNG : Bitmap.CompressFormat.JPEG;
            if (!picture.compress(format, 92, output)) throw ReaderImageData.invalid();
            return output.oversized ? null : output.toByteArray();
        } finally {
            picture.recycle();
        }
    }

    private static ChatImage preview(byte[] bytes, String revision) throws IOException {
        return new ChatImage(bytes, revision, decode(bytes, 256));
    }
}
