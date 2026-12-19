package app.peerspec.phone;

import java.io.IOException;
import java.security.MessageDigest;
import java.security.NoSuchAlgorithmException;
import java.util.Base64;
import java.util.Locale;
import java.util.regex.Pattern;

/** Validates a bounded, revision-pinned image transfer before handing bytes to a decoder. */
final class ReaderImageData {
    static final int CHUNK = 1024 * 1024;
    static final int MAX_BYTES = 8 * CHUNK;
    private static final Pattern REVISION = Pattern.compile("[0-9a-f]{64}");
    private static final String ALPHABET = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    record Header(String revision, String mediaType, int width, int height, int length) {}
    final Header header;
    final byte[] bytes;
    private int received;

    ReaderImageData(Header header, String expectedRevision, int remainingBudget) throws IOException {
        if (!validRevision(header.revision()) || expectedRevision != null && !expectedRevision.equals(header.revision())
                || !("image/png".equals(header.mediaType()) || "image/jpeg".equals(header.mediaType())
                        || "image/webp".equals(header.mediaType()))
                || !validDimensions(header.width(), header.height()) || header.length() <= 0
                || header.length() > Math.min(MAX_BYTES, remainingBudget)) {
            throw invalid();
        }
        this.header = header;
        bytes = new byte[header.length()];
    }

    static boolean validRevision(String revision) {
        return revision != null && REVISION.matcher(revision).matches();
    }

    static boolean validDimensions(int width, int height) {
        return width > 0 && height > 0 && width <= 8192 && height <= 8192
                && (long) width * height <= 16_777_216;
    }

    static boolean localImagePath(String path) {
        if (!relativePath(path)) return false;
        String lower = path.toLowerCase(Locale.ROOT);
        return lower.endsWith(".png") || lower.endsWith(".jpg")
                || lower.endsWith(".jpeg") || lower.endsWith(".webp");
    }

    static boolean relativePath(String path) {
        if (path == null || path.length() > 4096 || path.indexOf('\\') >= 0 || path.indexOf(':') >= 0) return false;
        for (int i = 0; i < path.length(); i++) {
            if (Character.isISOControl(path.charAt(i))) return false;
        }
        for (String part : path.split("/", -1)) {
            if (part.isEmpty() || part.equals(".") || part.equals("..")) return false;
        }
        return true;
    }

    int offset() { return received; }

    void append(Header chunkHeader, int offset, String encoded, Integer next) throws IOException {
        int length = Math.min(CHUNK, bytes.length - received);
        int end = received + length;
        if (!header.equals(chunkHeader) || received != offset || length <= 0
                || (end == bytes.length ? next != null : next == null || next != end)
                || encoded == null || encoded.length() != ((length + 2) / 3) * 4) throw invalid();
        byte[] chunk;
        try {
            chunk = Base64.getDecoder().decode(encoded);
        } catch (IllegalArgumentException badEncoding) {
            throw invalid();
        }
        if (chunk.length != length) throw invalid();
        int padding = (3 - length % 3) % 3;
        if (padding != 0) {
            int last = ALPHABET.indexOf(encoded.charAt(encoded.length() - padding - 1));
            if ((last & ((1 << (padding * 2)) - 1)) != 0) throw invalid();
        }
        System.arraycopy(chunk, 0, bytes, received, length);
        received = end;
    }

    void verifyComplete() throws IOException {
        if (received != bytes.length) throw invalid();
        try {
            byte[] digest = MessageDigest.getInstance("SHA-256").digest(bytes);
            for (int i = 0; i < digest.length; i++) {
                if ((digest[i] & 255) != Integer.parseInt(header.revision().substring(i * 2, i * 2 + 2), 16)) {
                    throw invalid();
                }
            }
        } catch (NoSuchAlgorithmException missing) {
            throw new IllegalStateException(missing);
        }
    }

    /** BitmapFactory rounds samples down to powers of two. Ceil division also bounds edge pixels. */
    static int sample(int width, int height, int targetWidth, int targetHeight, int maxPixels) {
        int size = 1;
        while (true) {
            int w = (width + size - 1) / size;
            int h = (height + size - 1) / size;
            if ((long) w * h <= maxPixels && (w <= targetWidth || h <= targetHeight)) return size;
            size *= 2;
        }
    }

    static final class InvalidPreview extends IOException {
        InvalidPreview() { super("Image preview unavailable."); }
    }
    static InvalidPreview invalid() { return new InvalidPreview(); }
}
