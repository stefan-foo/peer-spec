package app.peerspec.phone;

import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.Collections;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/**
 * In-memory answers for one ordinary question request from the paired computer. The request and
 * draft revision stay attached to the values so a retry cannot accidentally answer another run.
 */
final class PendingQuestion {
    static final int MAX_ANSWER_BYTES = 16 * 1024;
    static final int MAX_TOTAL_ANSWER_BYTES = 32 * 1024;

    static final class Option {
        final String label;
        final String description;

        Option(String label, String description) {
            this.label = label;
            this.description = description;
        }
    }

    static final class Item {
        final String id;
        final String header;
        final String question;
        final boolean allowsOther;
        final List<Option> options;

        Item(String id, String header, String question, boolean allowsOther, List<Option> options) {
            this.id = id;
            this.header = header;
            this.question = question;
            this.allowsOther = allowsOther;
            this.options = Collections.unmodifiableList(new ArrayList<>(options));
        }

        boolean offers(String label) {
            for (Option option : options) {
                if (option.label.equals(label)) return true;
            }
            return false;
        }
    }

    static final class Answer {
        final String questionId;
        final List<String> values;

        Answer(String questionId, List<String> values) {
            this.questionId = questionId;
            this.values = Collections.unmodifiableList(new ArrayList<>(values));
        }
    }

    final String runId;
    final String requestId;
    final long revision;
    final List<Item> items;
    private final Map<String, List<String>> values = new LinkedHashMap<>();

    PendingQuestion(String runId, String requestId, long revision, List<Item> items) {
        this.runId = runId;
        this.requestId = requestId;
        this.revision = revision;
        this.items = Collections.unmodifiableList(new ArrayList<>(items));
    }

    boolean isSameRequest(String runId, String requestId, long revision) {
        return this.runId.equals(runId) && this.requestId.equals(requestId) && this.revision == revision;
    }

    void choose(Item item, String label) {
        if (item.offers(label)) {
            values.put(item.id, Collections.singletonList(label));
        }
    }

    void setOther(Item item, String value) {
        if (item.options.isEmpty() || item.allowsOther) {
            values.put(item.id, Collections.singletonList(value));
        }
    }

    List<String> valuesFor(String questionId) {
        List<String> answer = values.get(questionId);
        return answer == null ? Collections.emptyList() : answer;
    }

    boolean canSubmit() {
        int totalBytes = 0;
        for (Item item : items) {
            List<String> answer = valuesFor(item.id);
            if (answer.isEmpty()) return false;
            for (String value : answer) {
                if (value.trim().isEmpty() || !validAnswerText(value)) return false;
                if (!item.options.isEmpty() && !item.offers(value) && !item.allowsOther) return false;
                totalBytes += utf8Bytes(value);
                if (totalBytes > MAX_TOTAL_ANSWER_BYTES) return false;
            }
        }
        return true;
    }

    List<Answer> answers() {
        List<Answer> result = new ArrayList<>();
        for (Item item : items) {
            result.add(new Answer(item.id, valuesFor(item.id)));
        }
        return result;
    }

    static boolean validAnswerText(String value) {
        if (value == null || value.trim().isEmpty() || utf8Bytes(value) > MAX_ANSWER_BYTES) return false;
        for (int offset = 0; offset < value.length();) {
            int codePoint = value.codePointAt(offset);
            if (Character.isISOControl(codePoint) && codePoint != '\t' && codePoint != '\n' && codePoint != '\r') {
                return false;
            }
            if (isDisplaySpoofControl(codePoint)) return false;
            offset += Character.charCount(codePoint);
        }
        return true;
    }

    private static int utf8Bytes(String value) {
        return value.getBytes(StandardCharsets.UTF_8).length;
    }

    private static boolean isDisplaySpoofControl(int codePoint) {
        return codePoint == 0x00AD
                || codePoint >= 0x0600 && codePoint <= 0x0605
                || codePoint == 0x061C
                || codePoint == 0x06DD
                || codePoint == 0x070F
                || codePoint >= 0x0890 && codePoint <= 0x0891
                || codePoint == 0x180E
                || codePoint >= 0x200B && codePoint <= 0x200F
                || codePoint >= 0x202A && codePoint <= 0x202E
                || codePoint == 0x2028
                || codePoint == 0x2029
                || codePoint >= 0x2060 && codePoint <= 0x2064
                || codePoint >= 0x2066 && codePoint <= 0x206F
                || codePoint == 0xFEFF
                || codePoint >= 0xFFF9 && codePoint <= 0xFFFB
                || codePoint == 0xE0001
                || codePoint >= 0xE0020 && codePoint <= 0xE007F;
    }
}
