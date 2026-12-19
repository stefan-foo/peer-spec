package app.peerspec.phone;

import java.util.List;

/** An explicit choice for one pending message. A missing choice leaves the PC in control. */
record ComposerModelChoice(String provider, String modelId, String effort) {
    record Model(String provider, String id, String label, List<String> efforts, String defaultEffort) {
        boolean matches(ComposerModelChoice choice) {
            return choice != null && provider.equals(choice.provider()) && id.equals(choice.modelId());
        }

        int initialEffort(ComposerModelChoice pending, ComposerModelChoice onPc) {
            if (matches(pending)) return efforts.indexOf(pending.effort());
            if (matches(onPc)) return efforts.indexOf(onPc.effort());
            return efforts.indexOf(defaultEffort);
        }
    }

    static String retryPayload(String mode, String body, ComposerModelChoice choice) {
        return retryPayload(mode, body, choice, null);
    }

    /** Includes the hidden document context in the local retry identity without changing text. */
    static String retryPayload(String mode, String body, ComposerModelChoice choice,
            String documentPath) {
        // Preserve outstanding request IDs from phones that predate model selection.
        String payload = choice == null
                ? mode + "\n" + body
                : "choice:" + part(choice.provider) + part(choice.modelId) + part(choice.effort)
                        + mode + "\n" + body;
        if (documentPath == null || documentPath.isEmpty()) return payload;
        return payload + "\ndocument:" + part(documentPath);
    }

    /** Length-prefix variable fields so message text cannot be mistaken for document or image context. */
    static String retryPayload(String mode, String body, ComposerModelChoice choice,
            String documentPath, String attachmentIdentity) {
        return "v2:" + part(mode) + part(body)
                + (choice == null ? "-" : "+" + part(choice.provider) + part(choice.modelId) + part(choice.effort))
                + (documentPath == null ? "-" : "+" + part(documentPath))
                + (attachmentIdentity == null ? "-" : "+" + part(attachmentIdentity));
    }

    private static String part(String value) {
        return value.length() + ":" + value;
    }
}
