package app.peerspec.phone;

import android.content.Context;
import android.net.ConnectivityManager;
import android.net.Network;
import android.net.NetworkCapabilities;
import android.net.TetheringInterface;
import android.net.TetheringManager;
import android.os.Build;
import android.os.Handler;
import android.os.Looper;

import java.net.Inet4Address;
import java.net.InterfaceAddress;
import java.net.NetworkInterface;
import java.net.SocketException;
import java.util.ArrayList;
import java.util.Collections;
import java.util.Comparator;
import java.util.HashSet;
import java.util.List;
import java.util.Set;

/** Actual WIFI tethering interfaces and their assigned IPv4 prefixes, shared by UI and client. */
final class HotspotLinks {
    private final Context context;
    private final ConnectivityManager connectivity;
    private final Handler main = new Handler(Looper.getMainLooper());
    private volatile List<HotspotNetwork> effective = Collections.emptyList();
    private Set<String> tetheredNames = Collections.emptySet();
    private Network defaultNetwork;
    private boolean defaultVpnOrUnknown;
    private volatile boolean started;
    private volatile long generation;
    private Runnable changed;
    private ConnectivityManager.NetworkCallback defaultCallback;
    private Api36 tethering;

    HotspotLinks(Context context) {
        this.context = context.getApplicationContext();
        connectivity = context.getSystemService(ConnectivityManager.class);
    }

    /** Starts observing the actual tethered interfaces and default VPN state on the main thread. */
    void start(Runnable changed) {
        if (started) throw new IllegalStateException("Hotspot observation is already active.");
        started = true;
        generation++;
        this.changed = changed;
        if (Build.VERSION.SDK_INT < 36 || connectivity == null) return;
        defaultNetwork = connectivity.getActiveNetwork();
        defaultVpnOrUnknown = unsafeDefault(defaultNetwork);
        long registration = generation;
        defaultCallback = new ConnectivityManager.NetworkCallback() {
            @Override public void onAvailable(Network network) {
                if (!started || generation != registration || defaultCallback != this) return;
                defaultNetwork = network;
                defaultVpnOrUnknown = true;
                rebuild();
            }

            @Override public void onCapabilitiesChanged(Network network, NetworkCapabilities capabilities) {
                if (!started || generation != registration || defaultCallback != this
                        || !network.equals(defaultNetwork)) return;
                defaultVpnOrUnknown = isVpn(capabilities);
                rebuild();
            }

            @Override public void onLost(Network network) {
                if (!started || generation != registration || defaultCallback != this
                        || !network.equals(defaultNetwork)) return;
                defaultNetwork = null;
                defaultVpnOrUnknown = false;
                rebuild();
            }
        };
        connectivity.registerDefaultNetworkCallback(defaultCallback, main);
        tethering = Api36.create(context);
        tethering.start(this);
    }

    /** Releases callbacks and makes the effective hotspot set empty. */
    void stop() {
        if (!started) return;
        started = false;
        generation++;
        if (tethering != null) tethering.stop();
        tethering = null;
        if (defaultCallback != null) connectivity.unregisterNetworkCallback(defaultCallback);
        defaultCallback = null;
        defaultNetwork = null;
        tetheredNames = Collections.emptySet();
        defaultVpnOrUnknown = false;
        effective = Collections.emptyList();
        changed = null;
    }

    /** Re-reads addresses only on interface names supplied by the tethering callback. */
    void refresh() {
        if (started) rebuild();
    }

    List<HotspotNetwork> snapshot() {
        return effective;
    }

    /** Returns the one current hotspot source for a canonical same-subnet peer, or no route. */
    HotspotNetwork linkFor(String peerAddress) {
        return matchFor(peerAddress).network();
    }

    /** Preserves ambiguity so another transport cannot silently replace two matching sources. */
    HotspotNetwork.Match matchFor(String peerAddress) {
        if (!started || unsafeDefault(connectivity == null ? null : connectivity.getActiveNetwork())) {
            return new HotspotNetwork.Match(null, false);
        }
        List<HotspotNetwork> assigned = new ArrayList<>();
        for (HotspotNetwork link : effective) {
            if (stillAssigned(link)) assigned.add(link);
        }
        return HotspotNetwork.select(assigned, peerAddress);
    }

    private void rebuild() {
        List<HotspotNetwork> found = new ArrayList<>();
        if (!defaultVpnOrUnknown) {
            for (String name : tetheredNames) {
                try {
                    NetworkInterface actual = NetworkInterface.getByName(name);
                    if (actual == null || !actual.isUp() || actual.isLoopback() || actual.isPointToPoint()) continue;
                    for (InterfaceAddress assigned : actual.getInterfaceAddresses()) {
                        if (!(assigned.getAddress() instanceof Inet4Address address)) continue;
                        try {
                            found.add(new HotspotNetwork(name, address.getHostAddress(),
                                    assigned.getNetworkPrefixLength()));
                        } catch (IllegalArgumentException invalid) {
                            // A tethered interface may have an unassigned or non-host address.
                        }
                    }
                } catch (SocketException unavailable) {
                    // No usable assigned address exists until the interface can be inspected.
                }
            }
        }
        found.sort(Comparator.comparing(HotspotNetwork::interfaceName)
                .thenComparing(HotspotNetwork::address)
                .thenComparingInt(HotspotNetwork::prefixLength));
        List<HotspotNetwork> next = Collections.unmodifiableList(new ArrayList<>(found));
        if (!next.equals(effective)) {
            effective = next;
            if (changed != null) changed.run();
        }
    }

    private static boolean stillAssigned(HotspotNetwork link) {
        try {
            NetworkInterface actual = NetworkInterface.getByName(link.interfaceName());
            if (actual == null || !actual.isUp() || actual.isLoopback() || actual.isPointToPoint()) return false;
            return actual.getInterfaceAddresses().stream().anyMatch(assigned ->
                    assigned.getAddress() instanceof Inet4Address
                    && assigned.getAddress().getHostAddress().equals(link.address())
                    && assigned.getNetworkPrefixLength() == link.prefixLength());
        } catch (SocketException unavailable) {
            return false;
        }
    }

    private boolean unsafeDefault(Network network) {
        return network != null && isVpn(connectivity.getNetworkCapabilities(network));
    }

    private static boolean isVpn(NetworkCapabilities capabilities) {
        return capabilities == null || capabilities.hasTransport(NetworkCapabilities.TRANSPORT_VPN)
                || !capabilities.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_VPN);
    }

    /** Isolates API 36 tethering symbols from older Android versions. */
    private static final class Api36 {
        private final TetheringManager manager;
        private TetheringManager.TetheringEventCallback callback;

        Api36(TetheringManager manager) { this.manager = manager; }

        static Api36 create(Context context) {
            return new Api36(context.getSystemService(TetheringManager.class));
        }

        void start(HotspotLinks owner) {
            if (manager == null) return;
            long registration = owner.generation;
            callback = new TetheringManager.TetheringEventCallback() {
                @Override public void onTetheredInterfacesChanged(Set<TetheringInterface> interfaces) {
                    if (!owner.started || owner.generation != registration
                            || owner.tethering != Api36.this || callback != this) return;
                    Set<String> names = new HashSet<>();
                    for (TetheringInterface tethered : interfaces) {
                        if (tethered.getType() == TetheringManager.TETHERING_WIFI) {
                            names.add(tethered.getInterface());
                        }
                    }
                    owner.tetheredNames = Collections.unmodifiableSet(new HashSet<>(names));
                    owner.rebuild();
                    long seen = owner.generation;
                    owner.main.postDelayed(() -> {
                        if (owner.started && owner.generation == seen) owner.rebuild();
                    }, 500);
                    owner.main.postDelayed(() -> {
                        if (owner.started && owner.generation == seen) owner.rebuild();
                    }, 2_000);
                }
            };
            manager.registerTetheringEventCallback(owner.context.getMainExecutor(), callback);
        }

        void stop() {
            if (manager != null && callback != null) manager.unregisterTetheringEventCallback(callback);
            callback = null;
        }
    }
}
