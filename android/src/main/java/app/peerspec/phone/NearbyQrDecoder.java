package app.peerspec.phone;

import com.google.zxing.BinaryBitmap;
import com.google.zxing.GrayscaleLuminanceSource;
import com.google.zxing.ReaderException;
import com.google.zxing.common.HybridBinarizer;
import com.google.zxing.qrcode.QRCodeReader;

/** Decodes one grayscale camera frame as a QR code; the caller validates the resulting URI. */
final class NearbyQrDecoder {
    private final QRCodeReader reader = new QRCodeReader();

    String decode(byte[] luminance, int width, int height) throws ReaderException {
        try {
            return reader.decode(new BinaryBitmap(new HybridBinarizer(
                    new GrayscaleLuminanceSource(width, height, luminance)))).getText();
        } finally {
            reader.reset();
        }
    }
}
