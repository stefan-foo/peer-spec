package app.peerspec.phone;

import java.util.List;

public final class SpecificationFileTreeTest {
    public static void main(String[] args) {
        var image = new SpecificationFileTree.File("evidence/screens/preview.png", "Preview", true);
        var tree = new SpecificationFileTree(List.of(
                image, file("tasks.md"), file("notes.md"), file("design.md"),
                file("evidence/requirements.md"), file("requirements.md")));
        var root = tree.children("").stream().map(SpecificationFileTree.Row::name).toList();
        if (!root.equals(List.of("requirements.md", "design.md", "tasks.md", "evidence", "notes.md"))) {
            throw new AssertionError(root);
        }
        var evidence = tree.children("evidence");
        if (evidence.size() != 2 || !evidence.get(0).folder() || !evidence.get(1).path().equals("evidence/requirements.md")) {
            throw new AssertionError(evidence);
        }
        var nested = tree.children("evidence/screens").get(0);
        if (nested.depth() != 2 || !nested.name().equals("preview.png") || !nested.file().equals(image)) {
            throw new AssertionError(nested);
        }
    }

    private static SpecificationFileTree.File file(String path) {
        return new SpecificationFileTree.File(path, path, true);
    }
}
