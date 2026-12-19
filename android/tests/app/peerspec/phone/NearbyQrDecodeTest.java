package app.peerspec.phone;

import java.io.BufferedReader;
import java.io.InputStream;
import java.io.InputStreamReader;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.List;

/** Decodes the exact grayscale symbol produced by the desktop pairing QR renderer. */
public final class NearbyQrDecodeTest {
    public static void main(String[] args) throws Exception {
        InputStream input = NearbyQrDecodeTest.class.getResourceAsStream("nearby-qr.txt");
        if (input == null) throw new AssertionError("Missing desktop QR fixture");
        List<String> rows = new ArrayList<>();
        try (BufferedReader reader = new BufferedReader(new InputStreamReader(input, StandardCharsets.US_ASCII))) {
            String row;
            while ((row = reader.readLine()) != null) rows.add(row);
        }
        if (rows.size() != 53 || rows.stream().anyMatch(row -> row.length() != 53)) {
            throw new AssertionError("Invalid desktop QR fixture dimensions");
        }
        int scale = 4;
        int width = 53 * scale;
        byte[] grayscale = new byte[width * width];
        for (int y = 0; y < 53; y++) {
            for (int x = 0; x < 53; x++) {
                char pixel = rows.get(y).charAt(x);
                if (pixel != '#' && pixel != '.') throw new AssertionError("Invalid QR fixture pixel");
                for (int dy = 0; dy < scale; dy++) {
                    for (int dx = 0; dx < scale; dx++) {
                        grayscale[(y * scale + dy) * width + x * scale + dx] =
                                (byte) (pixel == '#' ? 0 : 255);
                    }
                }
            }
        }
        String decoded = new NearbyQrDecoder().decode(grayscale, width, width);
        String expected = "peerspec://nearby?host=192.168.43.20&port=37841&pin="
                + "0123456789abcdef".repeat(4);
        if (!expected.equals(decoded)) throw new AssertionError("Decoded a different nearby endpoint");
        NearbyQrInvite.parse(decoded);
    }
}
