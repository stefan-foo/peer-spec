package app.peerspec.phone;

import java.util.Collection;
import java.util.HashMap;
import java.util.Map;
import java.util.Objects;

/** In-memory catalog presentation choices, isolated by approved computer identity. */
final class CatalogProjectChoices {
    static final int INITIAL_SPECIFICATIONS = 5;

    private record Choice(boolean expanded, boolean showAll) {}

    private final Map<String, Map<String, Choice>> byComputer = new HashMap<>();
    private String computerPin;

    void useComputer(String pin) {
        computerPin = Objects.requireNonNull(pin);
        byComputer.computeIfAbsent(pin, unused -> new HashMap<>());
    }

    boolean expanded(String projectId) {
        return choice(projectId).expanded();
    }

    boolean showsAll(String projectId) {
        return choice(projectId).showAll();
    }

    void setExpanded(String projectId, boolean expanded) {
        Choice previous = choice(projectId);
        current().put(projectId, new Choice(expanded, previous.showAll()));
    }

    void setAllExpanded(Collection<String> projectIds, boolean expanded) {
        // A global view action returns every project to its compact five-specification list.
        for (String projectId : projectIds) current().put(projectId, new Choice(expanded, false));
    }

    void setShowAll(String projectId, boolean showAll) {
        Choice previous = choice(projectId);
        current().put(projectId, new Choice(previous.expanded(), showAll));
    }

    /** Search reveals every matching row without changing its normal visibility choice. */
    boolean showsSpecification(String projectId, int index, boolean searching, boolean matches) {
        if (searching) return matches;
        Choice choice = choice(projectId);
        return choice.expanded() && (choice.showAll() || index < INITIAL_SPECIFICATIONS);
    }

    private Choice choice(String projectId) {
        return current().getOrDefault(projectId, new Choice(true, false));
    }

    private Map<String, Choice> current() {
        if (computerPin == null) throw new IllegalStateException("Choose a computer before showing projects.");
        return byComputer.get(computerPin);
    }
}
