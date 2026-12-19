package app.peerspec.phone;

/** Exact QR grammar and local endpoint checks, without Android or camera dependencies. */
public final class NearbyQrInviteTest {
    private static final String PIN = "a1b2c3d4".repeat(8);

    public static void main(String[] args) {
        accepts("10.0.0.1");
        accepts("172.16.255.254");
        accepts("172.31.0.1");
        accepts("192.168.1.2");
        rejects(null);
        rejects("");
        rejects("peerspec://nearby?host=8.8.8.8&port=37841&pin=" + PIN);
        rejects("peerspec://nearby?host=127.0.0.1&port=37841&pin=" + PIN);
        rejects("peerspec://nearby?host=172.32.0.1&port=37841&pin=" + PIN);
        rejects("peerspec://nearby?host=192.168.001.2&port=37841&pin=" + PIN);
        rejects("peerspec://nearby?host=10.0.0.256&port=37841&pin=" + PIN);
        rejects("peerspec://nearby?host=10%2E0.0.1&port=37841&pin=" + PIN);
        rejects("peerspec://nearby?host=10.0.0.1&port=37842&pin=" + PIN);
        rejects("peerspec://nearby?host=10.0.0.1&port=37841&pin=" + PIN.toUpperCase());
        rejects("peerspec://nearby?host=10.0.0.1&port=37841&pin=" + PIN + "#secret");
        rejects("peerspec://nearby?host=10.0.0.1&port=37841&pin=" + PIN + "&extra=1");
        rejects("peerspec://nearby?host=10.0.0.1&port=37841&pin=" + PIN + "\n");
        rejects("x".repeat(129));
    }

    private static void accepts(String host) {
        NearbyQrInvite invite = NearbyQrInvite.parse(
                "peerspec://nearby?host=" + host + "&port=37841&pin=" + PIN);
        if (!host.equals(invite.host) || !PIN.equals(invite.hostPin)) {
            throw new AssertionError("The parsed endpoint changed");
        }
    }

    private static void rejects(String value) {
        try {
            NearbyQrInvite.parse(value);
            throw new AssertionError("Accepted an invalid QR payload: " + value);
        } catch (IllegalArgumentException expected) {
            // A malformed QR cannot start a network request.
        }
    }
}
