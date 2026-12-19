package app.peerspec.phone;

/** Keeps a broad NSD result constrained to one current tethered source. */
final class HotspotDiscoveryPolicy {
    private HotspotDiscoveryPolicy() {}

    static boolean accepts(boolean nullNetwork, HotspotNetwork.Match hotspot, boolean joinedWifiAdmits) {
        return nullNetwork && !joinedWifiAdmits && !hotspot.ambiguous() && hotspot.network() != null;
    }

    static boolean acceptsWifi(boolean joinedWifiAdmits, HotspotNetwork.Match hotspot) {
        return joinedWifiAdmits && !hotspot.ambiguous() && hotspot.network() == null;
    }
}
