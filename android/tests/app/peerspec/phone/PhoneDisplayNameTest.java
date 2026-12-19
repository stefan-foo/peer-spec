package app.peerspec.phone;

public final class PhoneDisplayNameTest {
    public static void main(String[] args) {
        expect("Zoë’s test phone", " Zoë’s test phone ", "Model 8");
        expect("Example X+", null, "Example X+");
        expect("Ana & Jo’s 📱", "Ana & Jo’s 📱", "Model");
        expect("Model 8", "Phone\u202e123", "Model 8");
        expect("Model 8", "色".repeat(43), "Model 8");
        expect("Android phone", null, null);
    }

    private static void expect(String expected, String configured, String model) {
        String actual = PhoneDisplayName.forPairing(configured, model);
        if (!expected.equals(actual)) throw new AssertionError(actual);
    }
}
