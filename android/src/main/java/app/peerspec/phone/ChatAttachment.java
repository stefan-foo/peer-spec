package app.peerspec.phone;

import android.content.ContentResolver;
import android.database.Cursor;
import android.net.Uri;
import android.provider.OpenableColumns;

import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.nio.charset.StandardCharsets;
import java.security.MessageDigest;
import java.security.NoSuchAlgorithmException;
import java.util.Locale;

/** A private copy, immutable from selection through retry. Only ordinary files carry names. */
interface ChatAttachment {
    byte[] bytes();
    String revision();
    String name();

    record Document(byte[] bytes, String revision, String name) implements ChatAttachment {}

    static ChatAttachment pick(ContentResolver resolver, Uri uri, boolean files) throws IOException {
        try (InputStream stream = resolver.openInputStream(uri)) {
            if (!files) return ChatImage.prepare(stream);
            byte[] bytes = read(stream, PhoneRequestFrame.MAX_FILE_BYTES);
            // A document provider can label a photo as binary. Always strip photo metadata,
            // regardless of which picker supplied it or which extension was used.
            String mime = resolver.getType(uri);
            if (imageHeader(bytes) || mime != null && mime.startsWith("image/")) {
                return ChatImage.prepare(bytes);
            }
            try (Cursor row = resolver.query(uri, new String[]{OpenableColumns.DISPLAY_NAME}, null, null, null)) {
                int column = row == null ? -1 : row.getColumnIndex(OpenableColumns.DISPLAY_NAME);
                String name = column >= 0 && row.moveToFirst() ? row.getString(column) : null;
                return new Document(bytes, digest(bytes), checkedName(name));
            }
        }
    }

    private static boolean imageHeader(byte[] bytes) {
        String header = new String(bytes, 0, Math.min(bytes.length, 12), StandardCharsets.ISO_8859_1);
        return header.startsWith("\u0089PNG\r\n\u001a\n") || header.startsWith("\u00ff\u00d8\u00ff")
                || header.startsWith("GIF87a") || header.startsWith("GIF89a")
                || header.startsWith("RIFF") && header.startsWith("WEBP", 8);
    }

    /** A display name is never a path. Reject names the desktop would have to rewrite. */
    static String checkedName(String name) throws IOException {
        if (name != null && !name.isEmpty() && name.length() <= 255 && !name.endsWith(".")
                && !Character.isSpaceChar(name.charAt(0)) && !Character.isSpaceChar(name.charAt(name.length() - 1))
                && name.getBytes(StandardCharsets.UTF_8).length <= 255
                && name.codePoints().noneMatch(c -> Character.isISOControl(c) || Character.getType(c) == Character.FORMAT
                        || Character.getType(c) == Character.SURROGATE || "/\\<>:\"|?*".indexOf(c) >= 0)) {
            String stem = name.split("\\.", 2)[0].trim().toUpperCase(Locale.ROOT);
            if (!stem.matches("CON|PRN|AUX|NUL|(?:COM|LPT)[1-9]")) return name;
        }
        throw new ImageDrafts.Rejected("Choose a file with a valid name up to 255 bytes.");
    }

    static ChatAttachment restore(InputStream input, String expected, String name) throws IOException {
        if (name == null) return ChatImage.restore(input, expected);
        byte[] bytes = read(input, PhoneRequestFrame.MAX_FILE_BYTES);
        if (!digest(bytes).equals(expected) || imageHeader(bytes)) throw ReaderImageData.invalid();
        return new Document(bytes, expected, checkedName(name));
    }

    static String digest(byte[] value) {
        try {
            return PairingCode.hex(MessageDigest.getInstance("SHA-256").digest(value));
        } catch (NoSuchAlgorithmException unavailable) {
            throw new IllegalStateException(unavailable);
        }
    }

    static byte[] read(InputStream source, int limit) throws IOException {
        if (source == null) throw new IOException("Unavailable attachment");
        ByteArrayOutputStream bytes = new ByteArrayOutputStream();
        byte[] buffer = new byte[32 * 1024];
        int count;
        while ((count = source.read(buffer)) != -1) {
            if (count == 0) throw new IOException("Unreadable attachment");
            if (count > limit - bytes.size()) throw new ImageDrafts.Rejected(
                    limit == PhoneRequestFrame.MAX_FILE_BYTES ? "Choose a file up to 20 MiB." : "Choose a photo up to 8 MiB.");
            bytes.write(buffer, 0, count);
        }
        if (bytes.size() == 0) throw new ImageDrafts.Rejected("Empty files can’t be attached.");
        return bytes.toByteArray();
    }
}
