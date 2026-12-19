package app.peerspec.phone;

import java.util.regex.Matcher;
import java.util.regex.Pattern;

/**
 * The one-time invitation shown by a PeerSpec desktop host. The invitation is deliberately
 * retained only in memory. The fragment contains the secret, so it is not sent as an HTTP URL or
 * written to Android preferences.
 */
final class PairingInvite {
    static final int PORT = 37841;
    private static final Pattern PIN = Pattern.compile("[0-9a-f]{64}");
    private static final Pattern LINK = Pattern.compile(
            "peerspec://pair[?]host=([0-9.]{7,15})&port=" + PORT
                    + "&pin=([0-9a-f]{64})#([0-9a-f]{64})");
    private static final Pattern OCTET = Pattern.compile("0|[1-9][0-9]{0,2}");

    final String host;
    final int port;
    final String hostPin;
    final String secret;

    private PairingInvite(String host, int port, String hostPin, String secret) {
        this.host = host;
        this.port = port;
        this.hostPin = hostPin;
        this.secret = secret;
    }

    static PairingInvite parse(String value) throws IllegalArgumentException {
        if (value == null || value.length() > 256) {
            throw new IllegalArgumentException("Paste a PeerSpec pairing link.");
        }
        Matcher fields = LINK.matcher(value);
        if (!fields.matches() || !isPrivateIpv4(fields.group(1))) {
            throw new IllegalArgumentException("Use the home Wi-Fi pairing link from PeerSpec on your computer.");
        }
        return new PairingInvite(fields.group(1), PORT, fields.group(2), fields.group(3));
    }

    static boolean isValidStoredEndpoint(String host, int port, String hostPin) {
        return isPrivateIpv4(host) && port == PORT && hostPin != null && PIN.matcher(hostPin).matches();
    }

    static boolean isPrivateIpv4(String host) {
        if (host == null || host.length() > 15) return false;
        String[] octets = host.split("\\.", -1);
        if (octets.length != 4) return false;
        int[] values = new int[4];
        for (int i = 0; i < octets.length; i++) {
            if (!OCTET.matcher(octets[i]).matches()) return false;
            values[i] = Integer.parseInt(octets[i]);
            if (values[i] > 255) return false;
        }
        return values[0] == 10
                || (values[0] == 172 && values[1] >= 16 && values[1] <= 31)
                || (values[0] == 192 && values[1] == 168);
    }
}
