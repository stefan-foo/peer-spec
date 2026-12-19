package app.peerspec.phone;

import java.util.Arrays;

/** Golden vectors from collaboration/pairing_tests.rs. Both screens must agree independently. */
public final class PairingCodeTest {
    public static void main(String[] args) throws Exception {
        byte[] exporter = new byte[32];
        for (int i = 0; i < exporter.length; i++) exporter[i] = (byte) i;
        byte[] nonce = new byte[16];
        Arrays.fill(nonce, (byte) 0x33);
        if (!PairingCode.commitment(nonce).equals(
                "23b8c105b8097195dcca47bb3966f3af43f1cfb16ced3a924c3f741e4745fb03")) {
            throw new AssertionError("Phone and PC disagree on the nonce commitment.");
        }
        String code = PairingCode.compare(exporter, "00000000-0000-4000-8000-000000000001",
                "00000000-0000-4000-8000-000000000002", "11".repeat(32), "22".repeat(32),
                nonce, "44".repeat(16));
        if (!code.equals("189 091")) throw new AssertionError("Phone and PC comparison codes differ.");
    }
}
