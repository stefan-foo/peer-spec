package app.peerspec.phone;

import java.util.List;

public final class ComposerModelChoiceTest {
    public static void main(String[] args) {
        var model = new ComposerModelChoice.Model("provider", "model", "Example", List.of("low", "high"), "low");
        var onPc = new ComposerModelChoice("provider", "model", "high");
        var pending = new ComposerModelChoice("provider", "model", "low");
        check(model.initialEffort(null, onPc) == 1, "Use the conversation's effective effort");
        check(model.initialEffort(pending, onPc) == 0, "Restore this draft's unsent choice first");
        var missingLevel = new ComposerModelChoice("provider", "model", "no longer supported");
        check(model.initialEffort(missingLevel, onPc) == -1, "Require an explicit replacement for an unavailable level");
        var sameIdOtherProvider = new ComposerModelChoice("other", "model", "high");
        check(model.initialEffort(sameIdOtherProvider, null) == 0, "A model ID is scoped to its provider");

        String legacy = ComposerModelChoice.retryPayload("explain", "my text", null);
        check(legacy.equals("explain\nmy text"), "Reuse receipts saved by earlier phone builds");
        String first = ComposerModelChoice.retryPayload("explain", "my text", pending);
        check(!legacy.equals(first), "An explicit choice changes the request identity");
        check(first.equals(ComposerModelChoice.retryPayload("explain", "my text", pending)), "Preserve identical retries");
        check(!first.equals(ComposerModelChoice.retryPayload("explain", "my text", onPc)), "Reasoning changes the request");
        String withDocument = ComposerModelChoice.retryPayload("explain", "my text", pending, "README.md");
        check(!withDocument.equals(first), "Document context changes the request identity");
        check(withDocument.equals(ComposerModelChoice.retryPayload(
                "explain", "my text", pending, "README.md")), "Preserve context retries");
        check(!withDocument.equals(ComposerModelChoice.retryPayload(
                "explain", "my text", pending, "other.md")), "Document paths are request-bound");
        var a = new ComposerModelChoice("a:b", "c", "high");
        var b = new ComposerModelChoice("a", "b:c", "high");
        check(!ComposerModelChoice.retryPayload("refine", "p", a).equals(
                ComposerModelChoice.retryPayload("refine", "p", b)), "Model ID boundaries are unambiguous");
    }

    private static void check(boolean condition, String reason) {
        if (!condition) throw new AssertionError(reason);
    }
}
