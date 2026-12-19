package app.peerspec.phone;

import java.nio.ByteBuffer;
import java.nio.charset.StandardCharsets;
import java.security.GeneralSecurityException;
import java.security.MessageDigest;
import java.util.Arrays;
import java.util.Locale;
import java.util.regex.Pattern;
import javax.crypto.Mac;
import javax.crypto.spec.SecretKeySpec;

/** The Secured pairing transcript shared with the PC's collaboration/pairing.rs. */
final class PairingCode {
    static final String EXPORTER_LABEL = "EXPORTER-peerspec/1 pairing";
    private static final Pattern UUID_TEXT = Pattern.compile(
            "[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}");
    private static final char[] HEX = "0123456789abcdef".toCharArray();

    static boolean validSession(String session) {
        return session != null && UUID_TEXT.matcher(session).matches();
    }

    static String commitment(byte[] guestNonce) throws GeneralSecurityException {
        MessageDigest hash = MessageDigest.getInstance("SHA-256");
        hash.update(prefixed(ascii("peerspec/1 pairing commit")));
        return hex(hash.digest(guestNonce));
    }

    static String compare(byte[] exporter, String session, String epoch, String pcPin,
                          String phonePin, byte[] guestNonce, String hostNonce) throws GeneralSecurityException {
        if (exporter == null || exporter.length != 32 || guestNonce.length != 16
                || !validSession(session) || !validSession(epoch)) {
            throw new GeneralSecurityException("Invalid pairing challenge.");
        }
        Mac mac = Mac.getInstance("HmacSHA256");
        mac.init(new SecretKeySpec(exporter, "HmacSHA256"));
        for (byte[] part : new byte[][] {ascii("peerspec/1 pairing code"), ascii(session),
                ascii(epoch), ascii("secured"), decode(pcPin, 32), decode(phonePin, 32),
                guestNonce, decode(hostNonce, 16)}) {
            mac.update(prefixed(part));
        }
        byte[] tag = mac.doFinal();
        long code = Long.remainderUnsigned(ByteBuffer.wrap(tag).getLong(), 1_000_000L);
        Arrays.fill(tag, (byte) 0);
        return String.format(Locale.ROOT, "%03d %03d", code / 1000, code % 1000);
    }

    static String hex(byte[] bytes) {
        char[] text = new char[bytes.length * 2];
        for (int i = 0; i < bytes.length; i++) {
            text[2 * i] = HEX[(bytes[i] & 0xff) >>> 4];
            text[2 * i + 1] = HEX[bytes[i] & 0xf];
        }
        return new String(text);
    }

    static byte[] decode(String text, int bytes) throws GeneralSecurityException {
        if (text.length() != 2 * bytes || !text.matches("[0-9a-f]+")) {
            throw new GeneralSecurityException("Invalid pairing challenge.");
        }
        byte[] result = new byte[bytes];
        for (int i = 0; i < bytes; i++) {
            result[i] = (byte) Integer.parseInt(text.substring(2 * i, 2 * i + 2), 16);
        }
        return result;
    }

    private static byte[] ascii(String text) { return text.getBytes(StandardCharsets.US_ASCII); }
    private static byte[] prefixed(byte[] bytes) {
        return ByteBuffer.allocate(4 + bytes.length).putInt(bytes.length).put(bytes).array();
    }
}
