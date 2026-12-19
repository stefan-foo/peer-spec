package app.peerspec.phone;

import java.net.Inet4Address;
import java.net.InetAddress;
import java.net.UnknownHostException;
import java.util.List;

/** One IPv4 address actually assigned to a WIFI tethering interface, with its prefix. */
record HotspotNetwork(String interfaceName, String address, int prefixLength) {
    record Match(HotspotNetwork network, boolean ambiguous) {}

    HotspotNetwork {
        if (interfaceName == null || interfaceName.isEmpty()
                || !PairingInvite.isPrivateIpv4(address)
                || prefixLength < 1 || prefixLength > 30) {
            throw new IllegalArgumentException("Invalid hotspot interface address.");
        }
        int local = ipv4(address);
        int first = (local >>> 24) & 0xff;
        int minimumPrivatePrefix = first == 10 ? 8 : first == 172 ? 12 : 16;
        if (prefixLength < minimumPrivatePrefix) {
            throw new IllegalArgumentException("The hotspot prefix extends outside its private address block.");
        }
        int mask = mask(prefixLength);
        if (local == (local & mask) || local == ((local & mask) | ~mask)) {
            throw new IllegalArgumentException("The hotspot address is not a usable host address.");
        }
    }

    /** Accepts only another canonical private host on this interface's own IPv4 subnet. */
    boolean admits(String peerAddress) {
        if (!PairingInvite.isPrivateIpv4(peerAddress)) return false;
        int local = ipv4(address);
        int peer = ipv4(peerAddress);
        int mask = mask(prefixLength);
        int network = local & mask;
        return (peer & mask) == network
                && peer != network
                && peer != (network | ~mask)
                && peer != local;
    }

    /** Chooses exactly one eligible source; overlap is distinct from no route. */
    static Match select(List<HotspotNetwork> links, String peerAddress) {
        HotspotNetwork selected = null;
        for (HotspotNetwork link : links) {
            if (!link.admits(peerAddress)) continue;
            if (selected != null) return new Match(null, true);
            selected = link;
        }
        return new Match(selected, false);
    }

    Inet4Address localAddress() {
        return inet4(address);
    }

    static Inet4Address peerAddress(String address) {
        if (!PairingInvite.isPrivateIpv4(address)) {
            throw new IllegalArgumentException("Use a canonical private IPv4 address.");
        }
        return inet4(address);
    }

    private static Inet4Address inet4(String address) {
        int value = ipv4(address);
        byte[] bytes = {
                (byte) (value >>> 24), (byte) (value >>> 16),
                (byte) (value >>> 8), (byte) value
        };
        try {
            return (Inet4Address) InetAddress.getByAddress(bytes);
        } catch (UnknownHostException impossible) {
            throw new IllegalStateException(impossible);
        }
    }

    private static int mask(int prefixLength) {
        return -1 << (32 - prefixLength);
    }

    private static int ipv4(String address) {
        String[] octets = address.split("\\.", -1);
        return (Integer.parseInt(octets[0]) << 24)
                | (Integer.parseInt(octets[1]) << 16)
                | (Integer.parseInt(octets[2]) << 8)
                | Integer.parseInt(octets[3]);
    }
}
