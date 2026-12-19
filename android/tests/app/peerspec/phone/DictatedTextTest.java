package app.peerspec.phone;

public final class DictatedTextTest {
    public static void main(String[] args) {
        check("hello", 5, 5, "world", " world");
        check("hello world", 0, 5, " Hi ", "Hi");
        check("hello, world", 5, 5, " there", " there");
        check("a𝒳", 1, 1, "two", " two ");
        check("First.", 6, 6, "Next sentence.", " Next sentence.");
        check("After", 0, 0, "Ready?", "Ready? ");
        check("Један", 5, 5, "два", " два");
        check("Šta želiš?", 4, 4, "još", "još ");
    }

    private static void check(String draft, int start, int end, String words, String expected) {
        if (!expected.equals(DictatedText.atSelection(draft, start, end, words))) throw new AssertionError(draft);
    }
}
