package app.peerspec.phone;

import java.io.IOException;
import java.security.MessageDigest;
import java.util.Arrays;
import java.util.Base64;
import java.util.HexFormat;

public final class ReaderImageDataTest {
    public static void main(String[] args) throws Exception {
        byte[] image = new byte[ReaderImageData.CHUNK + 1];
        Arrays.fill(image, (byte) 37);
        String revision = HexFormat.of().formatHex(MessageDigest.getInstance("SHA-256").digest(image));
        ReaderImageData.Header header = new ReaderImageData.Header(revision, "image/webp", 64, 32, image.length);
        ReaderImageData data = new ReaderImageData(header, revision, image.length);
        String first = Base64.getEncoder().encodeToString(Arrays.copyOf(image, ReaderImageData.CHUNK));
        rejects(() -> data.append(header, 0, first, null), "early terminator");
        rejects(() -> data.append(header, 0, first, 1), "overlapping chunk");
        rejects(() -> data.append(header, 1, first, ReaderImageData.CHUNK), "missing first byte");
        data.append(header, 0, first, ReaderImageData.CHUNK);
        rejects(data::verifyComplete, "truncated response");
        rejects(() -> data.append(header, data.offset(), "JR==", null), "nonzero padding bits");
        rejects(() -> data.append(header, data.offset(), "JQ!=", null), "non-base64 character");
        rejects(() -> data.append(header, data.offset(), "JQ", null), "missing padding");
        ReaderImageData.Header changed = new ReaderImageData.Header("0".repeat(64), "image/webp", 64, 32, image.length);
        rejects(() -> data.append(changed, data.offset(), "JQ==", null), "revision changes mid-transfer");
        data.append(header, data.offset(), "JQ==", null);
        data.verifyComplete();
        rejects(() -> data.append(header, data.offset(), "JQ==", null), "extra chunk");
        rejects(() -> new ReaderImageData(changed, revision, image.length), "stale inline reference");
        rejects(() -> new ReaderImageData(header, revision, image.length - 1), "page byte budget");
        ReaderImageData.Header wrongHash = new ReaderImageData.Header(revision, "image/png", 1, 1, 1);
        ReaderImageData mismatched = new ReaderImageData(wrongHash, revision, 1);
        mismatched.append(wrongHash, 0, "JQ==", null);
        rejects(mismatched::verifyComplete, "contents differ from digest");
        rejects(() -> headerWith(revision, "image/svg+xml", 1, 1, 1), "executable format");
        rejects(() -> headerWith(revision, "image/png", 8193, 1, 1), "axis bound");
        rejects(() -> headerWith(revision, "image/png", 4097, 4096, 1), "pixel bound");
        rejects(() -> headerWith(revision, "image/png", 16, 16, ReaderImageData.MAX_BYTES + 1), "byte bound");
        check(ReaderImageData.sample(4096, 4096, 900, 1600, 2_097_152) == 4, "full image memory cap");
        check(ReaderImageData.sample(4096, 4096, 900, 440, 262_144) == 8, "inline memory cap");
        check(ReaderImageData.sample(31, 19, 900, 440, 262_144) == 1, "no needless downsampling");
    }

    private static void headerWith(String revision, String mime, int width, int height, int length) throws IOException {
        new ReaderImageData(new ReaderImageData.Header(revision, mime, width, height, length), null, Integer.MAX_VALUE);
    }

    private interface Attempt { void run() throws IOException; }
    private static void rejects(Attempt action, String name) {
        try { action.run(); } catch (IOException expected) { return; }
        throw new AssertionError(name);
    }
    private static void check(boolean condition, String message) {
        if (!condition) throw new AssertionError(message);
    }
}
