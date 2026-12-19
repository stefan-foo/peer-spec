package app.peerspec.phone;

import java.util.List;

/** Broad discovery is accepted only when a unique current tethered source owns the peer. */
public final class HotspotDiscoveryPolicyTest {
    public static void main(String[] args) {
        HotspotNetwork hotspot = new HotspotNetwork("ap0", "10.189.36.1", 24);
        HotspotNetwork overlapping = new HotspotNetwork("ap1", "10.189.36.2", 24);
        HotspotNetwork.Match unique = HotspotNetwork.select(List.of(hotspot), "10.189.36.165");
        check(HotspotDiscoveryPolicy.accepts(true, unique, false));
        check(!HotspotDiscoveryPolicy.accepts(false, unique, false));
        check(!HotspotDiscoveryPolicy.accepts(true, unique, true));
        check(!HotspotDiscoveryPolicy.accepts(true,
                HotspotNetwork.select(List.of(hotspot, overlapping), "10.189.36.165"), false));
        check(!HotspotDiscoveryPolicy.accepts(true,
                HotspotNetwork.select(List.of(hotspot), "192.168.137.1"), false));
        check(HotspotDiscoveryPolicy.acceptsWifi(true,
                HotspotNetwork.select(List.of(hotspot), "192.168.137.1")));
        check(!HotspotDiscoveryPolicy.acceptsWifi(true, unique));
        check(!HotspotDiscoveryPolicy.acceptsWifi(true,
                HotspotNetwork.select(List.of(hotspot, overlapping), "10.189.36.165")));
        check(!HotspotDiscoveryPolicy.acceptsWifi(false,
                HotspotNetwork.select(List.of(hotspot), "192.168.137.1")));
        String pin = "a".repeat(64);
        check(PairingInvite.isValidStoredEndpoint("10.189.36.165", 37841, pin));
        check(!PairingInvite.isValidStoredEndpoint("10.189.36.165", 37842, pin));
        check(!PairingInvite.isValidStoredEndpoint("10.189.36.165", 37841, "invalid"));
        check(!PairingInvite.isValidStoredEndpoint("8.8.8.8", 37841, pin));
    }

    private static void check(boolean passed) {
        if (!passed) throw new AssertionError("Invalid hotspot discovery decision");
    }
}
