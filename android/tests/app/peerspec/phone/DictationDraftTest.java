package app.peerspec.phone;

public final class DictationDraftTest {
    public static void main(String[] args) {
        DictationDraft session = new DictationDraft("Explain ", 8, 8);
        DictationDraft.Result first = session.apply("Explain ", "the design");
        check(first != null, "First partial is accepted");
        check(first.document().equals("Explain the design"), "First partial is visible in the draft");

        DictationDraft.Result revised = session.apply(first.document(), "the design system");
        check(revised != null, "Second partial is accepted");
        check(revised.document().equals("Explain the design system"), "Second partial revises the first");

        DictationDraft.Result finalWords = session.apply(revised.document(), "the design system clearly");
        check(finalWords != null, "Final result is accepted");
        check(finalWords.document().equals("Explain the design system clearly"), "Final result is not duplicated");

        check(session.apply("Explain the design system clearly!", "stale") == null,
                "A callback after manual typing cannot overwrite the draft");
        session.invalidate();
        check(session.apply(finalWords.document(), "late callback") == null,
                "A callback after the stale session cannot mutate the accepted draft");

        DictationDraft selected = new DictationDraft("Keep original text", 5, 13);
        String partial = selected.apply("Keep original text", "replacement").document();
        check(selected.discard(partial + "!") == null, "Cancel preserves concurrent edits");
        DictationDraft.Result undo = selected.discard(partial);
        check(undo != null && partial.substring(0, undo.start()).concat(undo.replacement())
                        .concat(partial.substring(undo.end())).equals("Keep original text"),
                "Cancel restores the selected text after a partial result");
        check(selected.apply(undo.document(), "late final") == null, "Late finals cannot undo cancel");

        DictationDraft serbian = new DictationDraft("Poruka: ", 8, 8);
        String spoken = serbian.apply("Poruka: ", "Да ли").document();
        check(serbian.apply(spoken, "Да ли ради ћирилица?").document().equals("Poruka: Да ли ради ћирилица?"),
                "Serbian Cyrillic partials are replaced by the final transcript");
        DictationDraft latin = new DictationDraft("Izmeni tekst.", 7, 12);
        String revisedText = latin.apply("Izmeni tekst.", "članak o đacima").document();
        check(revisedText.equals("Izmeni članak o đacima.") && latin.discard(revisedText).document().equals("Izmeni tekst."),
                "Serbian Latin letters survive replacement and cancel restores the selection");
    }

    private static void check(boolean condition, String reason) {
        if (!condition) throw new AssertionError(reason);
    }
}
