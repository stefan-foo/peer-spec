package app.peerspec.phone;

import java.util.ArrayList;
import java.util.Collections;
import java.util.Comparator;
import java.util.HashMap;
import java.util.HashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;

/** Groups inventory entries by their PC-relative paths; opening a file uses that exact path. */
final class SpecificationFileTree {
    record File(String path, String title, boolean readable) {}
    record Row(String path, String name, int depth, File file) {
        boolean folder() { return file == null; }
    }

    private final Map<String, List<Row>> children = new HashMap<>();

    SpecificationFileTree(List<File> files) {
        Set<String> folders = new HashSet<>();
        for (File file : files) {
            String parent = "";
            // The PC inventory walks up to 20 directory levels. Bound work before making prefixes.
            String[] parts = file.path().split("/", 23);
            if (parts.length > 22) throw new IllegalArgumentException("The document path is too deep.");
            for (int i = 0; i < parts.length; i++) {
                String name = parts[i];
                if (name.isEmpty() || name.equals(".") || name.equals("..")) {
                    throw new IllegalArgumentException("The computer returned an invalid document path.");
                }
                String path = parent.isEmpty() ? name : parent + "/" + name;
                boolean leaf = i == parts.length - 1;
                if (leaf || folders.add(path)) {
                    children.computeIfAbsent(parent, key -> new ArrayList<>())
                            .add(new Row(path, name, i, leaf ? file : null));
                }
                parent = path;
            }
        }
        Comparator<Row> order = Comparator.comparingInt(SpecificationFileTree::priority)
                .thenComparing(Row::name, String.CASE_INSENSITIVE_ORDER).thenComparing(Row::name);
        for (List<Row> siblings : children.values()) siblings.sort(order);
    }

    private static int priority(Row row) {
        if (row.folder()) return 3;
        return switch (row.path()) {
            case "requirements.md" -> 0;
            case "design.md" -> 1;
            case "tasks.md" -> 2;
            default -> 4;
        };
    }

    List<Row> children(String folder) {
        return children.getOrDefault(folder, Collections.emptyList());
    }
}
