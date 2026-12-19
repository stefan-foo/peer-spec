package app.peerspec.phone;

public final class ComputerNameTest {
    public static void main(String[] args) {
        for (String name : new String[]{"DESKTOP-EXAMPLE", "Büro-PC", "Studio PC (2)", "office.local"}) {
            if (!name.equals(ComputerName.from(name))) throw new AssertionError("Expected the device name verbatim");
        }
        for (String name : new String[]{null, "", "   ", "  PC", "--", "Office\u202ePC", "PC\nStudio",
                "192.168.1.2", "Office (192.168.1.2)", "10.0.0.1:37841", "fe80::1", "é".repeat(32)}) {
            if (ComputerName.from(name) != null) throw new AssertionError("Expected an unnamed device");
        }
    }
}
