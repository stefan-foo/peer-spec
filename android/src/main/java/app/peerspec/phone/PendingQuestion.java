package app.peerspec.phone;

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
                if (!validAnswerText(value)) return false;
                if (!item.options.isEmpty() && !item.offers(value) && !item.allowsOther) return false;
                totalBytes += PhoneText.utf8Bytes(value);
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
        return value != null && !value.trim().isEmpty() && PhoneText.utf8Bytes(value) <= MAX_ANSWER_BYTES
                && PhoneText.supported(value);
    }
}
