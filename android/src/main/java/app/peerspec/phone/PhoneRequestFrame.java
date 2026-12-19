package app.peerspec.phone;

import java.io.DataOutputStream;
import java.io.IOException;
import java.io.OutputStream;
import java.nio.charset.StandardCharsets;
import java.util.Arrays;
import java.util.Base64;
import java.util.List;

/** Length-prefixed JSON. Stream each attachment in base64 blocks without copying a whole gallery into JSON. */
final class PhoneRequestFrame {
    static final int MAX_ATTACHMENTS = 10;
    static final int MAX_FILE_BYTES = 20 * 1024 * 1024;
    static final int MAX_BYTES = 32 * 1024 * 1024;
    private static final int BLOCK = 48 * 1024; // Multiple of three, so only the final block needs padding.
    private static final byte[] START = ",\"attachments\":[".getBytes(StandardCharsets.US_ASCII);
    private static final byte[] ITEM = "{\"bytes\":\"".getBytes(StandardCharsets.US_ASCII);
    private static final byte[] END_ITEM = "\"}".getBytes(StandardCharsets.US_ASCII);
    private static final byte[] END = "]}".getBytes(StandardCharsets.US_ASCII);

    private PhoneRequestFrame() {}

    /** No bytes have been sent. Retrying the unchanged request cannot succeed. */
    static final class TooLarge extends IOException {
        TooLarge() { super("The request is too large. Shorten the text and try again."); }
    }

    /** The Android caller quotes the optional filename with JSONObject.quote before framing. */
    record Part(byte[] bytes, String quotedName) {
        byte[] prefix() {
            return quotedName == null ? ITEM
                    : ("{\"name\":" + quotedName + ",\"bytes\":\"").getBytes(StandardCharsets.UTF_8);
        }
    }

    /** Metadata is a serialized nonempty JSONObject without any attachments field. */
    static void write(OutputStream output, String metadata, List<Part> attachments) throws IOException {
        byte[] json = metadata.getBytes(StandardCharsets.UTF_8);
        int overhead = json.length;
        if (!attachments.isEmpty()) {
            if (attachments.size() > MAX_ATTACHMENTS || json.length <= 2 || json[json.length - 1] != '}') {
                throw new IOException("Invalid attachment request.");
            }
            overhead += START.length + END.length - 1 + attachments.size() - 1;
            for (Part part : attachments) overhead += part.prefix().length + END_ITEM.length;
        }
        if (overhead > 64 * 1024) throw new TooLarge();
        int length = overhead;
        int remaining = MAX_BYTES;
        for (Part part : attachments) {
            byte[] bytes = part.bytes();
            if (bytes.length == 0 || bytes.length > MAX_FILE_BYTES || bytes.length > remaining) {
                throw new IOException("Check attachment sizes.");
            }
            remaining -= bytes.length;
            length += 4 * ((bytes.length + 2) / 3);
        }
        DataOutputStream frame = new DataOutputStream(output);
        frame.writeInt(length);
        if (attachments.isEmpty()) {
            frame.write(json);
        } else {
            frame.write(json, 0, json.length - 1);
            frame.write(START);
            Base64.Encoder encoder = Base64.getEncoder();
            for (int i = 0; i < attachments.size(); i++) {
                if (i > 0) frame.writeByte(',');
                Part part = attachments.get(i);
                frame.write(part.prefix());
                byte[] bytes = part.bytes();
                for (int pos = 0; pos < bytes.length; pos += BLOCK) {
                    int end = Math.min(bytes.length, pos + BLOCK);
                    frame.write(encoder.encode(Arrays.copyOfRange(bytes, pos, end)));
                }
                frame.write(END_ITEM);
            }
            frame.write(END);
        }
        frame.flush();
    }
}
