package app.peerspec.phone;

/** Runs on the build JDK. Only the desktop-emitted grammar may select an endpoint. */
public final class PairingInviteTest {
    public static void main(String[] args) {
        String pin = "ab".repeat(32);
        String link = "peerspec://pair?host=192.168.1.42&port=37841&pin=" + pin + "#" + "ec".repeat(32);
        PairingInvite parsed = PairingInvite.parse(link);
        if (!parsed.host.equals("192.168.1.42") || !parsed.hostPin.equals(pin)) {
            throw new AssertionError("A desktop invitation must retain its exact address and key.");
        }
        for (String invalid : new String[]{
                link.replace("pair?", "someone@pair?"), link.replace("pair?", "pair:443?"),
                link.replace("192.168.1.42", "192.168.01.42"), link.replace("192.168.1.42", "192.168.+1.42"),
                link.replace("192.168.1.42", "192.168.1.256"), link.replace("192.168.1.42", "127.0.0.1"),
                link.replace("192.168.1.42", "example.com"), link.replace("37841", "037841"),
                link.replace("&pin=", "&host=10.0.0.2&pin="), link + "0", link + "\n",
                link.replace("192", "%31%39%32"), link.replace("192", "１９２")
        }) {
            try {
                PairingInvite.parse(invalid);
                throw new AssertionError("An ambiguous invitation was accepted.");
            } catch (IllegalArgumentException expected) {
                // Rejected before any endpoint or socket is created.
            }
        }
    }
}
