package app.peerspec.phone;

import java.util.regex.Matcher;
import java.util.regex.Pattern;

/** Public PC endpoint read from a local QR code; it carries no pairing credential. */
final class NearbyQrInvite {
    private static final Pattern QR = Pattern.compile(
            "peerspec://nearby[?]host=([0-9.]{7,15})&port=37841&pin=([0-9a-f]{64})");
    private static final int MAX_LENGTH = 128;

    final String host;
    final String hostPin;

    private NearbyQrInvite(String host, String hostPin) {
        this.host = host;
        this.hostPin = hostPin;
    }

    static NearbyQrInvite parse(String value) {
        if (value == null || value.length() > MAX_LENGTH) {
            throw new IllegalArgumentException("Scan a PeerSpec nearby QR code.");
        }
        Matcher fields = QR.matcher(value);
        if (!fields.matches() || !PairingInvite.isPrivateIpv4(fields.group(1))) {
            throw new IllegalArgumentException("Scan the nearby QR code shown by PeerSpec on your PC.");
        }
        return new NearbyQrInvite(fields.group(1), fields.group(2));
    }
}
