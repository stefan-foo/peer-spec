package app.peerspec.phone;

import java.util.List;

/** Project identity, compact visibility, search, and computer isolation. */
public final class CatalogProjectChoicesTest {
    public static void main(String[] args) {
        CatalogProjectChoices choices = new CatalogProjectChoices();
        choices.useComputer("pc-one");
        check(choices.expanded("project-a"));
        check(choices.showsSpecification("project-a", 4, false, true));
        check(!choices.showsSpecification("project-a", 5, false, true));

        choices.setExpanded("project-a", false);
        check(!choices.showsSpecification("project-a", 0, false, true));
        check(choices.showsSpecification("project-a", 5, true, true));
        check(!choices.showsSpecification("project-a", 5, true, false));
        check(!choices.expanded("project-a"));

        choices.setExpanded("project-a", true);
        choices.setShowAll("project-a", true);
        check(choices.showsSpecification("project-a", 5, false, true));
        choices.setAllExpanded(List.of("project-a", "project-b"), false);
        check(!choices.expanded("project-a") && !choices.expanded("project-b"));
        choices.setAllExpanded(List.of("project-a", "project-b"), true);
        check(!choices.showsSpecification("project-a", 5, false, true));
        check(!choices.showsSpecification("project-b", 5, false, true));

        choices.useComputer("pc-two");
        check(choices.expanded("project-a"));
        check(!choices.showsSpecification("project-a", 5, false, true));
        choices.setExpanded("project-a", false);
        choices.useComputer("pc-one");
        check(choices.expanded("project-a") && !choices.showsAll("project-a"));
        check(choices.expanded("project-b"));
    }

    private static void check(boolean passed) {
        if (!passed) throw new AssertionError("Unexpected project catalog choice");
    }
}
