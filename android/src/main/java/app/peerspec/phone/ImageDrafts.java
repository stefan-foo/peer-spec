package app.peerspec.phone;

import android.content.Context;
import android.content.SharedPreferences;

import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.util.ArrayList;
import java.util.Base64;
import java.util.Collections;
import java.util.List;
import java.util.StringJoiner;

/** Ordered content references for one draft. Repeated attachments share a private file but each
 * occurrence counts towards the desktop limits. Files are accessed on the serial image queue. */
final class ImageDrafts {
    static final String COUNT_ERROR = "Attach up to 10 items per message.";
    static final String SIZE_ERROR = "Attachments exceed 32 MiB together. Choose fewer or smaller files.";

    interface Source {
        ChatAttachment read() throws IOException;
    }

    /** A missing copy remains a visible, removable slot and blocks Send. */
    record Entry(String reference, ChatAttachment attachment) {
        String revision() { return digestOf(reference); }
    }
    static final class Rejected extends IOException {
        Rejected(String message) { super(message); }
    }

    private final Context context;
    private final SharedPreferences preferences;

    ImageDrafts(Context context, SharedPreferences preferences) {
        this.context = context;
        this.preferences = preferences;
    }

    SharedPreferences.Editor edit() { return preferences.edit(); }
    boolean contains(String owner) { return preferences.contains(key(owner)); }

    private static String key(String owner) { return "image:" + owner; }
    private File file(String owner, String revision) {
        return new File(context.getNoBackupFilesDir(), "chat-" + owner + "-" + revision);
    }

    /** Existing photos are bare digests. Files append a name token without list delimiters. */
    private static String reference(ChatAttachment item) {
        if (item.name() == null) return item.revision();
        return item.revision() + ":" + Base64.getUrlEncoder().withoutPadding()
                .encodeToString(item.name().getBytes(StandardCharsets.UTF_8));
    }

    private static String digestOf(String reference) {
        int separator = reference.indexOf(':');
        return separator < 0 ? reference : reference.substring(0, separator);
    }

    private static String revisions(List<Entry> entries) {
        if (entries.isEmpty()) return null;
        StringJoiner refs = new StringJoiner(",");
        for (Entry entry : entries) refs.add(entry.reference());
        return refs.toString();
    }

    List<Entry> load(String owner) {
        String stored = preferences.getString(key(owner), null);
        if (stored == null) return Collections.emptyList();
        String[] refs = stored.split(",", PhoneRequestFrame.MAX_ATTACHMENTS + 1);
        if (refs.length > PhoneRequestFrame.MAX_ATTACHMENTS) return Collections.singletonList(new Entry(stored, null));
        List<Entry> entries = new ArrayList<>();
        long remaining = PhoneRequestFrame.MAX_BYTES;
        for (String ref : refs) {
            String revision = digestOf(ref);
            ChatAttachment item = null;
            if (ReaderImageData.validRevision(revision)) {
                File copy = file(owner, revision);
                if (copy.length() <= remaining) {
                    try (FileInputStream input = new FileInputStream(copy)) {
                        String name = ref.equals(revision) ? null : new String(Base64.getUrlDecoder()
                                .decode(ref.substring(revision.length() + 1)), StandardCharsets.UTF_8);
                        item = ChatAttachment.restore(input, revision, name);
                        if (!ref.equals(reference(item))) throw new IOException("Invalid attachment reference");
                        remaining -= item.bytes().length;
                    } catch (IOException | IllegalArgumentException invalid) {
                        item = null;
                    }
                }
            }
            entries.add(new Entry(ref, item));
        }
        return entries;
    }

    /** Validate the whole selection before publishing any change. Re-read after a cold picker return. */
    List<Entry> append(String owner, List<Entry> cached, List<Source> sources) throws IOException {
        String previous = preferences.getString(key(owner), null);
        List<Entry> existing = java.util.Objects.equals(previous, revisions(cached)) ? cached : load(owner);
        if (existing.size() + sources.size() > PhoneRequestFrame.MAX_ATTACHMENTS) throw new Rejected(COUNT_ERROR);
        long remaining = PhoneRequestFrame.MAX_BYTES;
        for (Entry entry : existing) {
            if (entry.attachment() == null) throw new Rejected("Remove unavailable attachments before adding more.");
            remaining -= entry.attachment().bytes().length;
        }
        List<Entry> next = new ArrayList<>(existing);
        for (Source source : sources) {
            ChatAttachment item = source.read();
            remaining -= item.bytes().length;
            if (remaining < 0) throw new Rejected(SIZE_ERROR);
            next.add(new Entry(reference(item), item));
        }

        List<File> created = new ArrayList<>();
        try {
            for (int i = existing.size(); i < next.size(); i++) {
                Entry entry = next.get(i);
                if (uses(next.subList(0, i), entry.revision())) continue;
                File destination = file(owner, entry.revision());
                created.add(destination);
                try (FileOutputStream output = new FileOutputStream(destination)) {
                    output.write(entry.attachment().bytes());
                    output.getFD().sync();
                }
            }
            if (!edit().putString(key(owner), revisions(next)).commit()) {
                // A failed commit may have changed SharedPreferences in memory.
                edit().putString(key(owner), previous).apply();
                throw new Rejected("Couldn’t save the attachments. Check available storage.");
            }
            return next;
        } catch (IOException | SecurityException error) {
            for (File copy : created) Files.deleteIfExists(copy.toPath());
            throw error;
        }
    }

    private static boolean uses(List<Entry> entries, String revision) {
        for (Entry entry : entries) if (revision.equals(entry.revision())) return true;
        return false;
    }

    void saveReferences(SharedPreferences.Editor edit, String owner, List<Entry> remaining) {
        edit.putString(key(owner), revisions(remaining));
    }

    void deleteUnused(String owner, List<Entry> before, List<Entry> remaining) throws IOException {
        for (Entry entry : before) {
            if (ReaderImageData.validRevision(entry.revision()) && !uses(remaining, entry.revision())) {
                Files.deleteIfExists(file(owner, entry.revision()).toPath());
            }
        }
    }
}
