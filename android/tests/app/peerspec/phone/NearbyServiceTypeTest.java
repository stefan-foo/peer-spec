package app.peerspec.phone;

/** Android returns a leading dot for resolved service types on the mDNS backend. */
public final class NearbyServiceTypeTest {
    public static void main(String[] args) {
        check(NearbyServiceType.isResolved("_peerspec-pc._tcp"));
        check(NearbyServiceType.isResolved("_peerspec-pc._tcp."));
        check(NearbyServiceType.isResolved("._peerspec-pc._tcp"));
        check(NearbyServiceType.isResolved("_peerspec-pc._tcp.local."));
        check(!NearbyServiceType.isResolved(null));
        check(!NearbyServiceType.isResolved("._peerspec-pc._udp"));
        check(!NearbyServiceType.isResolved("._peerspec-pc._tcp.evil"));
    }

    private static void check(boolean passed) {
        if (!passed) throw new AssertionError("Unexpected resolved service type decision");
    }
}
