package app.peerspec.phone;

/** Exact DNS-SD service type forms returned by Android's NSD discovery and resolution. */
final class NearbyServiceType {
    static final String TYPE = "_peerspec-pc._tcp";

    private NearbyServiceType() {}

    static boolean isResolved(String value) {
        return TYPE.equals(value) || (TYPE + ".").equals(value)
                || ("." + TYPE).equals(value) || (TYPE + ".local.").equals(value);
    }
}
