package app.peerspec.phone;

import android.net.ConnectivityManager;
import android.net.LinkAddress;
import android.net.LinkProperties;
import android.net.Network;
import android.net.NetworkCapabilities;
import android.net.RouteInfo;

import java.net.Inet4Address;
import java.net.InetAddress;
import java.util.HashSet;
import java.util.Set;
import java.util.function.Consumer;

/** The phone's private IPv4 address and routes on its current, non-VPN default Wi-Fi network. */
record WifiLink(Network network, String address, Set<RouteInfo> routes) {
    static boolean isDirectWifi(NetworkCapabilities capabilities) {
        return capabilities != null && capabilities.hasTransport(NetworkCapabilities.TRANSPORT_WIFI)
                && capabilities.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_VPN);
    }

    private static WifiLink from(Network network, LinkProperties properties) {
        if (properties == null) return null;
        for (LinkAddress link : properties.getLinkAddresses()) {
            if (!(link.getAddress() instanceof Inet4Address)) continue;
            String address = link.getAddress().getHostAddress();
            if (!PairingInvite.isPrivateIpv4(address)) continue;
            Set<RouteInfo> routes = new HashSet<>();
            for (RouteInfo route : properties.getRoutes()) {
                if (route.getDestination().getAddress() instanceof Inet4Address) routes.add(route);
            }
            return new WifiLink(network, address, routes);
        }
        return null;
    }

    /** A direct joined-Wi-Fi route to this exact peer, with a usable local subnet address. */
    static boolean admits(LinkProperties properties, String peerAddress) {
        if (properties == null || !PairingInvite.isPrivateIpv4(peerAddress)) return false;
        InetAddress peer = HotspotNetwork.peerAddress(peerAddress);
        boolean connectedRoute = properties.getRoutes().stream().anyMatch(route ->
                !route.hasGateway() && !route.isDefaultRoute()
                        && route.getDestination().getAddress() instanceof Inet4Address
                        && route.getDestination().contains(peer));
        if (!connectedRoute) return false;
        for (LinkAddress local : properties.getLinkAddresses()) {
            if (!(local.getAddress() instanceof Inet4Address)) continue;
            try {
                if (new HotspotNetwork("joined-wifi", local.getAddress().getHostAddress(),
                        local.getPrefixLength()).admits(peerAddress)) return true;
            } catch (IllegalArgumentException invalid) {
                // This address cannot select a direct private IPv4 peer.
            }
        }
        return false;
    }

    /** Uses the ordered callback payloads. Synchronous lookups can still describe the previous default. */
    static final class Observer extends ConnectivityManager.NetworkCallback {
        private final Consumer<WifiLink> change;
        private Network current;
        private LinkProperties properties;
        private boolean directWifi;

        Observer(Consumer<WifiLink> change) { this.change = change; }

        @Override public void onAvailable(Network network) {
            current = network;
            directWifi = false;
            properties = null;
            change.accept(null);
        }

        @Override public void onCapabilitiesChanged(Network network, NetworkCapabilities capabilities) {
            if (!network.equals(current)) return;
            directWifi = isDirectWifi(capabilities);
            change.accept(directWifi ? from(network, properties) : null);
        }

        @Override public void onLinkPropertiesChanged(Network network, LinkProperties properties) {
            if (!network.equals(current)) return;
            this.properties = properties;
            change.accept(directWifi ? from(network, properties) : null);
        }

        @Override public void onLost(Network network) {
            if (!network.equals(current)) return;
            current = null;
            properties = null;
            directWifi = false;
            change.accept(null);
        }
    }
}
