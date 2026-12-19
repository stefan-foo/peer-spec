package app.peerspec.phone;

import java.util.List;

/** Exercises the exact IPv4 subnet policy without Android framework or a live hotspot. */
public final class HotspotNetworkTest {
    public static void main(String[] args) {
        HotspotNetwork hotspot = new HotspotNetwork("ap0", "192.168.43.1", 24);
        accept(hotspot, "192.168.43.2");
        accept(hotspot, "192.168.43.254");
        for (String peer : new String[]{
                "192.168.43.1", "192.168.43.0", "192.168.43.255", "192.168.44.2",
                "172.20.1.2", "10.0.0.2", "8.8.8.8", "192.168.043.2",
                "192.168.43.256", "desktop.local", "::1"
        }) reject(hotspot, peer);

        HotspotNetwork small = new HotspotNetwork("ap1", "10.2.3.1", 30);
        accept(small, "10.2.3.2");
        reject(small, "10.2.3.0");
        reject(small, "10.2.3.3");
        HotspotNetwork other = new HotspotNetwork("ap1", "192.168.43.5", 24);
        HotspotNetwork.Match unique = HotspotNetwork.select(List.of(hotspot), "192.168.43.2");
        if (!hotspot.equals(unique.network()) || unique.ambiguous()) {
            throw new AssertionError("A single hotspot source must be selected.");
        }
        HotspotNetwork.Match overlap = HotspotNetwork.select(List.of(hotspot, other), "192.168.43.2");
        if (!overlap.ambiguous() || overlap.network() != null) {
            throw new AssertionError("Overlapping hotspot addresses must stay ambiguous.");
        }
        if (HotspotNetwork.select(List.of(hotspot), "192.168.44.2").network() != null) {
            throw new AssertionError("A peer outside the hotspot must not select a source.");
        }

        invalid("ap0", "192.168.43.1", 8);
        invalid("ap0", "172.20.1.1", 8);
        invalid("ap0", "10.1.1.1", 7);
        invalid("ap0", "192.168.43.0", 24);
        invalid("ap0", "192.168.43.255", 24);
        invalid("ap0", "192.168.43.1", 31);
        invalid("", "192.168.43.1", 24);
    }

    private static void accept(HotspotNetwork network, String address) {
        if (!network.admits(address)) throw new AssertionError("Denied local peer " + address);
    }

    private static void reject(HotspotNetwork network, String address) {
        if (network.admits(address)) throw new AssertionError("Admitted invalid peer " + address);
    }

    private static void invalid(String iface, String address, int prefix) {
        try {
            new HotspotNetwork(iface, address, prefix);
            throw new AssertionError("Accepted invalid source " + address + "/" + prefix);
        } catch (IllegalArgumentException expected) {
            // No socket can be selected from this source.
        }
    }
}
