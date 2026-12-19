package app.peerspec.phone;

import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.DataInputStream;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.util.Base64;
import java.util.Collections;
import java.util.List;
import java.util.Random;

public final class PhoneRequestFrameTest {
    private static final String MESSAGE = "{\"body\":\"Слика 🖼\"}";

    public static void main(String[] args) throws IOException {
        check(List.of(), MESSAGE);
        byte[] first = {(byte) 255, (byte) 254};
        for (int extra = -1; extra <= 2; extra++) {
            byte[] second = new byte[48 * 1024 + extra];
            new Random(42).nextBytes(second);
            check(List.of(new PhoneRequestFrame.Part(first, null), new PhoneRequestFrame.Part(second, "\"План.pdf\"")),
                    MESSAGE.substring(0, MESSAGE.length() - 1)
                    + ",\"attachments\":[{\"bytes\":\"//4=\"},{\"name\":\"План.pdf\",\"bytes\":\""
                    + Base64.getEncoder().encodeToString(second) + "\"}]}");
        }
        reject(List.of(new byte[0]));
        reject(Collections.nCopies(11, first));
        reject(Collections.nCopies(10, new byte[3_900_000]));
        reject(List.of(new byte[PhoneRequestFrame.MAX_FILE_BYTES + 1]));
        ByteArrayOutputStream output = new ByteArrayOutputStream();
        try {
            PhoneRequestFrame.write(output, "{\"text\":\"" + "\\n".repeat(32768) + "\"}", List.of());
            throw new AssertionError("Sent metadata larger than the PC accepts");
        } catch (PhoneRequestFrame.TooLarge expected) {
            if (output.size() != 0) throw new AssertionError("Sent a partial request");
        }
    }

    private static void check(List<PhoneRequestFrame.Part> images, String expected) throws IOException {
        ByteArrayOutputStream output = new ByteArrayOutputStream();
        PhoneRequestFrame.write(output, MESSAGE, images);
        DataInputStream stream = new DataInputStream(new ByteArrayInputStream(output.toByteArray()));
        if (stream.readInt() != stream.available()) throw new AssertionError("Wrong UTF-8 frame length");
        if (!expected.equals(new String(stream.readAllBytes(), StandardCharsets.UTF_8))) {
            throw new AssertionError("Image order or block padding changed");
        }
    }

    private static void reject(List<byte[]> images) throws IOException {
        ByteArrayOutputStream output = new ByteArrayOutputStream();
        try {
            PhoneRequestFrame.write(output, MESSAGE, images.stream()
                    .map(bytes -> new PhoneRequestFrame.Part(bytes, null)).toList());
            throw new AssertionError("Invalid gallery sent");
        } catch (IOException expected) {
            if (output.size() != 0) throw new AssertionError("Partial frame written");
        }
    }
}
