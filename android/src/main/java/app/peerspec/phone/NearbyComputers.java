package app.peerspec.phone;

import android.content.Context;
import android.net.ConnectivityManager;
import android.net.Network;
import android.net.NetworkCapabilities;
import android.net.nsd.NsdManager;
import android.net.nsd.NsdServiceInfo;
import android.net.wifi.WifiManager;
import android.os.Build;
import android.os.Handler;
import android.os.ext.SdkExtensions;

import java.net.Inet4Address;
import java.net.InetAddress;
import java.nio.charset.StandardCharsets;
import java.util.ArrayDeque;
import java.util.Arrays;
import java.util.Collections;
import java.util.IdentityHashMap;
import java.util.List;
import java.util.Map;

/** Foreground DNS-SD browser. Advertisements suggest an endpoint and never establish its identity. */
final class NearbyComputers implements NsdManager.DiscoveryListener {
    private static final String TYPE = NearbyServiceType.TYPE;
    private static final int MAX_SERVICES = 24;
    private static final int MAX_RESOLVE_RETRIES = 2;
    private static final long RESOLVE_RETRY_DELAY_MS = 500;
    interface Observer {
        void found(String name, PhoneClient.SavedConnection endpoint);
        void lost(String name);
        void failed();
    }

    final Network wifi;
    final boolean hotspotSearch;
    private final HotspotLinks hotspotLinks;
    private final Context context;
    private final Handler main;
    private final Observer observer;
    private final NsdManager manager;
    private final Map<NsdServiceInfo, Boolean> known = new IdentityHashMap<>();
    private final Map<NsdServiceInfo, Integer> resolveRetries = new IdentityHashMap<>();
    private final ArrayDeque<NsdServiceInfo> queue = new ArrayDeque<>();
    private boolean browsing;
    private boolean resolving;
    private boolean scopedDiscoveryAvailable;
    private long generation;
    private WifiManager.MulticastLock lock;

    NearbyComputers(Context context, Network wifi, HotspotLinks hotspotLinks,
            Handler main, Observer observer) {
        this.context = context;
        this.wifi = wifi;
        this.hotspotSearch = false;
        this.hotspotLinks = hotspotLinks;
        this.main = main;
        this.observer = observer;
        manager = context.getSystemService(NsdManager.class);
    }

    /** A foreground, time-limited all-interface query for a reported Wi-Fi hotspot. */
    NearbyComputers(Context context, HotspotLinks hotspotLinks, Handler main, Observer observer) {
        this.context = context;
        this.wifi = null;
        this.hotspotSearch = true;
        this.hotspotLinks = hotspotLinks;
        this.main = main;
        this.observer = observer;
        manager = context.getSystemService(NsdManager.class);
    }

    void start() {
        if (browsing) return;
        generation++;
        int extension = Build.VERSION.SDK_INT >= 33 ? SdkExtensions.getExtensionVersion(33) : 0;
        scopedDiscoveryAvailable = extension >= 3 || Build.VERSION.SDK_INT >= 34;
        try {
            if (extension < 7) {
                WifiManager wifiManager = context.getApplicationContext().getSystemService(WifiManager.class);
                lock = wifiManager.createMulticastLock("PeerSpecNearby");
                lock.acquire();
            }
            if (hotspotSearch) {
                if (Build.VERSION.SDK_INT < 36 || hotspotLinks.snapshot().isEmpty()
                        || unsafeDefaultNetwork()) {
                    releaseLock();
                    observer.failed();
                    return;
                }
                // A null Network asks Android's NSD service to search all interfaces, including
                // tethering downstreams that do not have an Android Network object.
                manager.discoverServices(TYPE, NsdManager.PROTOCOL_DNS_SD,
                        (Network) null, main::post, this);
            } else if (scopedDiscoveryAvailable) {
                manager.discoverServices(TYPE, NsdManager.PROTOCOL_DNS_SD, wifi, main::post, this);
            } else {
                manager.discoverServices(TYPE, NsdManager.PROTOCOL_DNS_SD, this);
            }
            browsing = true;
        } catch (SecurityException | IllegalArgumentException error) {
            releaseLock();
            observer.failed();
        }
    }

    void stop() {
        generation++;
        if (browsing) {
            browsing = false;
            try {
                manager.stopServiceDiscovery(this);
            } catch (IllegalArgumentException alreadyStopped) {
                // NSD may unregister the listener before its failure callback reaches us.
            }
        }
        resolving = false;
        releaseLock();
        known.clear();
        resolveRetries.clear();
        queue.clear();
    }

    private void releaseLock() {
        if (lock != null && lock.isHeld()) lock.release();
        lock = null;
    }

    @Override public void onDiscoveryStarted(String type) {}
    @Override public void onDiscoveryStopped(String type) {}
    @Override public void onStopDiscoveryFailed(String type, int reason) {}
    @Override public void onStartDiscoveryFailed(String type, int reason) {
        main.post(() -> {
            if (!browsing) return;
            browsing = false;
            releaseLock();
            observer.failed();
        });
    }

    // Older Android versions permit one service resolution at a time.
    @Override public void onServiceFound(NsdServiceInfo info) {
        main.post(() -> {
            String name = info.getServiceName();
            if (!browsing || (hotspotSearch && info.getNetwork() != null)
                    || (!hotspotSearch && scopedDiscoveryAvailable && info.getNetwork() != null
                            && !wifi.equals(info.getNetwork()))
                    || !validName(name)
                    || (!hotspotSearch && known.keySet().stream().anyMatch(
                            service -> name.equals(service.getServiceName())))
                    || known.size() >= MAX_SERVICES) return;
            known.put(info, Boolean.TRUE);
            queue.add(info);
            resolveNext();
        });
    }
    @Override public void onServiceLost(NsdServiceInfo info) {
        main.post(() -> {
            if (!browsing || (hotspotSearch && info.getNetwork() != null)
                    || (!hotspotSearch && scopedDiscoveryAvailable && info.getNetwork() != null
                            && !wifi.equals(info.getNetwork()))) return;
            // A broad query can return the same name on multiple downstream interfaces.
            // Its loss notice does not identify a resolved endpoint, so keep those rows until
            // the bounded run ends and validate the route again when a row is selected.
            if (hotspotSearch) return;
            NsdServiceInfo removed = known.keySet().stream()
                    .filter(service -> info.getServiceName().equals(service.getServiceName()))
                    .findFirst().orElse(null);
            if (removed == null) return;
            known.remove(removed);
            queue.remove(removed);
            resolveRetries.remove(removed);
            observer.lost(info.getServiceName());
        });
    }

    private void resolveNext() {
        if (!browsing || resolving || queue.isEmpty()) return;
        NsdServiceInfo original = queue.remove();
        resolving = true;
        long activeGeneration = generation;
        manager.resolveService(original, new NsdManager.ResolveListener() {
            @Override public void onResolveFailed(NsdServiceInfo info, int reason) {
                main.post(() -> {
                    if (!browsing || generation != activeGeneration) return;
                    resolving = false;
                    if (known.containsKey(original)) {
                        int retries = resolveRetries.getOrDefault(original, 0);
                        if (retries < MAX_RESOLVE_RETRIES) {
                            resolveRetries.put(original, retries + 1);
                            main.postDelayed(() -> {
                                if (browsing && generation == activeGeneration
                                        && known.containsKey(original)) {
                                    queue.add(original);
                                    resolveNext();
                                }
                            }, RESOLVE_RETRY_DELAY_MS * (retries + 1));
                        }
                    }
                    resolveNext();
                });
            }
            @Override public void onServiceResolved(NsdServiceInfo info) {
                main.post(() -> {
                    if (!browsing || generation != activeGeneration) return;
                    resolving = false;
                    if (known.containsKey(original)) {
                        resolveRetries.remove(original);
                        publish(info, original.getServiceName());
                    }
                    resolveNext();
                });
            }
        });
    }

    private void publish(NsdServiceInfo info, String name) {
        if (hotspotSearch && info.getNetwork() != null) return;
        if (!hotspotSearch && scopedDiscoveryAvailable && info.getNetwork() != null
                && !wifi.equals(info.getNetwork())) return;
        if (hotspotSearch && !NearbyServiceType.isResolved(info.getServiceType())) return;
        Map<String, byte[]> attributes = info.getAttributes();
        if (!Arrays.equals(attributes.get("v"), new byte[]{'1'})) return;
        byte[] pin = attributes.get("pin");
        if (pin == null || pin.length != 64) return;
        String key = new String(pin, StandardCharsets.US_ASCII);
        List<InetAddress> addresses = Build.VERSION.SDK_INT >= 34 ? info.getHostAddresses()
                : Collections.singletonList(info.getHost());
        PhoneClient.SavedConnection hotspotEndpoint = null;
        for (InetAddress ip : addresses) {
            if (!(ip instanceof Inet4Address)
                    || !PairingInvite.isValidStoredEndpoint(ip.getHostAddress(), info.getPort(), key)) continue;
            if (hotspotSearch) {
                HotspotNetwork.Match match = hotspotLinks.matchFor(ip.getHostAddress());
                if (!HotspotDiscoveryPolicy.accepts(info.getNetwork() == null, match,
                        onJoinedWifiLink(ip))) continue;
                if (hotspotEndpoint != null && !hotspotEndpoint.host.equals(ip.getHostAddress())) return;
                hotspotEndpoint = new PhoneClient.SavedConnection(ip.getHostAddress(), info.getPort(), key);
                continue;
            }
            // A nearby advertisement can point to a different private network, even when
            // Android scoped the discovery query to Wi-Fi.
            HotspotNetwork.Match hotspot = hotspotLinks.matchFor(ip.getHostAddress());
            if (!HotspotDiscoveryPolicy.acceptsWifi(onWifiLink(ip), hotspot)) continue;
            observer.found(name, new PhoneClient.SavedConnection(ip.getHostAddress(), info.getPort(), key));
            return;
        }
        if (hotspotEndpoint != null) observer.found(name, hotspotEndpoint);
    }

    private boolean onJoinedWifiLink(InetAddress address) {
        ConnectivityManager connectivity = context.getSystemService(ConnectivityManager.class);
        if (connectivity == null) return true;
        Network active = connectivity.getActiveNetwork();
        if (active == null) return false;
        if (!WifiLink.isDirectWifi(connectivity.getNetworkCapabilities(active))) return false;
        return WifiLink.admits(connectivity.getLinkProperties(active), address.getHostAddress());
    }

    private boolean unsafeDefaultNetwork() {
        ConnectivityManager connectivity = context.getSystemService(ConnectivityManager.class);
        if (connectivity == null) return true;
        Network active = connectivity.getActiveNetwork();
        if (active == null) return false;
        NetworkCapabilities capabilities = connectivity.getNetworkCapabilities(active);
        return capabilities == null || capabilities.hasTransport(NetworkCapabilities.TRANSPORT_VPN)
                || !capabilities.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_VPN);
    }

    private boolean onWifiLink(InetAddress address) {
        ConnectivityManager connectivity = context.getSystemService(ConnectivityManager.class);
        return connectivity != null && WifiLink.admits(
                connectivity.getLinkProperties(wifi), address.getHostAddress());
    }

    private static boolean validName(String name) {
        if (name == null || name.isEmpty() || name.length() > 63 || !name.equals(name.trim())) return false;
        return name.codePoints().allMatch(c -> Character.isLetterOrDigit(c) || c == ' ' || c == '-'
                || c == '.' || c == '_' || c == '(' || c == ')');
    }
}
