package app.peerspec.phone;

import java.util.HashSet;
import java.util.Set;

/** One PC snapshot covers ordinals after its cursor, through the page end or the end of the thread. */
final class TranscriptPage {
    final long after;
    final Long lastOrdinal;
    final boolean hasMore;
    private final Set<String> messageIds = new HashSet<>();

    TranscriptPage(long after, Long lastOrdinal, boolean hasMore) {
        this.after = after;
        this.lastOrdinal = lastOrdinal;
        this.hasMore = hasMore;
    }

    void record(String id) {
        messageIds.add(id);
    }

    boolean withdrew(String id, Long ordinal) {
        if (ordinal == null || ordinal <= after || messageIds.contains(id)) return false;
        return !hasMore || (lastOrdinal != null && ordinal <= lastOrdinal);
    }

    /** Earlier pages walk forward from zero until they meet the latest page's exclusive cursor. */
    boolean hasUnloadedHistory(long olderCursor) {
        return olderCursor < after;
    }
}
