package app.peerspec.phone;

import android.content.Context;
import android.content.ContentResolver;
import android.content.SharedPreferences;
import android.net.ConnectivityManager;
import android.net.Network;
import android.net.ssl.SSLSockets;
import android.os.CancellationSignal;
import android.os.ParcelFileDescriptor;
import android.os.Build;
import android.provider.Settings;
import android.system.ErrnoException;
import android.system.Os;
import android.system.OsConstants;

import org.json.JSONException;
import org.json.JSONObject;

import java.io.EOFException;
import java.io.IOException;
import java.io.InputStream;
import java.io.UncheckedIOException;
import java.net.InetSocketAddress;
import java.net.Proxy;
import java.net.Socket;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.nio.charset.StandardCharsets;
import java.security.GeneralSecurityException;
import java.security.KeyPairGenerator;
import java.security.KeyStore;
import java.security.MessageDigest;
import java.security.SecureRandom;
import java.security.cert.Certificate;
import java.security.cert.X509Certificate;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collections;
import java.util.Comparator;
import java.util.IdentityHashMap;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.concurrent.Callable;
import java.util.concurrent.ScheduledFuture;
import java.util.concurrent.ScheduledThreadPoolExecutor;
import java.util.concurrent.TimeUnit;

import javax.net.ssl.KeyManagerFactory;
import javax.net.ssl.SSLContext;
import javax.net.ssl.SSLParameters;
import javax.net.ssl.SSLSocket;
import javax.net.ssl.TrustManager;
import javax.net.ssl.X509TrustManager;
import javax.security.auth.x500.X500Principal;

import android.security.keystore.KeyGenParameterSpec;
import android.security.keystore.KeyProperties;

/**
 * Outgoing local Wi-Fi or phone-hotspot client for the desktop Phone access boundary. The class owns
 * the Android Keystore identity and the pinned TLS setup. It never caches specification or
 * transcript data and never logs pairing material.
 */
final class PhoneClient {
    static final int MAX_RESPONSE_BYTES = 4 * 1024 * 1024;
    private static final int CONNECT_TIMEOUT_MS = 8_000;
    private static final int READ_TIMEOUT_MS = 15_000;
    private static final String NO_LOCAL_ROUTE = "Connect your phone to the same Wi-Fi as the computer or use this phone’s hotspot.";
    private static final String AMBIGUOUS_LOCAL_ROUTE = "The computer matches more than one local network. Disconnect one Wi-Fi connection and try again.";
    /** Only locally written connection failures may be shown before a peer is trusted. */
    private static final class ConnectionFailure extends IOException {
        ConnectionFailure(String message) { super(message); }
        ConnectionFailure(String message, Throwable cause) { super(message, cause); }
    }

    /** A pinned, previously saved PC explicitly rejected this phone's key. */
    static final class AdmissionRequired extends IOException {
        AdmissionRequired() {
            super(android.os.Build.VERSION.SDK_INT >= 31
                    ? "This PC no longer allows this phone. Open Remote control on your PC and start pairing again."
                    : "This PC no longer allows this phone. Open a pairing link in Remote control on your PC.");
        }
    }

    static String pairingFailureMessage(Exception failure) {
        return failure instanceof ConnectionFailure ? failure.getMessage()
                : "Couldn’t establish a secure pairing session. Try again.";
    }
    private static final ScheduledThreadPoolExecutor DEADLINES = socketDeadlines();
    // v2 permits Conscrypt's TLS 1.3 ECDSA CertificateVerify path, which asks AndroidKeyStore for
    // the prehashed NONEwithECDSA operation. The pre-release SHA256-only alias cannot be updated
    // in place, so a discrete alias makes the migration deterministic and forces re-pairing.
    private static final String KEY_ALIAS = "peer-spec-phone-identity-v2";
    private static final String LEGACY_KEY_ALIAS = "peer-spec-phone-identity";
    private static final String PREFS = "phone_connection";
    private static final String PREF_HOST = "host";
    private static final String PREF_PORT = "port";
    private static final String PREF_PIN = "pin";
    private static final String PREF_COMPUTER_NAME = "computer_name";
    private static final String PREF_IDENTITY_VERSION = "identity_version";
    private static final String PREF_FINISH_HOST = "finish_host";
    private static final String PREF_FINISH_PIN = "finish_pin";
    private static final String PREF_FINISH_SESSION = "finish_session";
    private static final String PREF_PAUSED_PIN = "paused_pin";
    // Existing single-PC installations already have a selected slot. Only non-selected
    // computers need additional slots, keyed by their approved TLS pin at the fixed port.
    private static final String OTHER_HOST = "other_host:";
    private static final String OTHER_NAME = "other_name:";
    private static final String OTHER_PAUSED = "other_paused:";
    private static final String PREF_UNPAIR_HOST = "unpair_host";
    private static final String PREF_UNPAIR_PORT = "unpair_port";
    private static final String PREF_UNPAIR_PIN = "unpair_pin";
    private static final int IDENTITY_VERSION = 2;

    /** Only the explicit pairing flow may contact a PC that is not selected. */
    private enum SocketUse { WORKSPACE, UPLOAD, MANAGE_SELECTED, PAIRING }

    private final SharedPreferences preferences;
    private final ContentResolver settings;
    private final KeyStore keyStore;
    private final ConnectivityManager connectivityManager;
    private final HotspotLinks hotspotLinks;
    private final String clientPin;
    private final Object socketLock = new Object();
    private final Set<Socket> activeSockets = Collections.newSetFromMap(new IdentityHashMap<>());
    private boolean networkPaused;
    private long socketGeneration;

    PhoneClient(Context context, HotspotLinks hotspotLinks) throws GeneralSecurityException, IOException {
        preferences = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE);
        settings = context.getContentResolver();
        connectivityManager = context.getSystemService(ConnectivityManager.class);
        this.hotspotLinks = java.util.Objects.requireNonNull(hotspotLinks);
        if (connectivityManager == null) {
            throw new GeneralSecurityException("Android could not access network status.");
        }
        keyStore = KeyStore.getInstance("AndroidKeyStore");
        keyStore.load(null);
        boolean identityMissing = !keyStore.containsAlias(KEY_ALIAS);
        if (identityMissing || preferences.getInt(PREF_IDENTITY_VERSION, 0) != IDENTITY_VERSION) {
            // Clear old admission and receipts before generating a replacement key. A failed
            // preference write must remain retryable on the next launch with the old key still absent.
            // This private preferences file contains only pairings and recovery records.
            if (!preferences.edit().clear()
                    .putInt(PREF_IDENTITY_VERSION, IDENTITY_VERSION)
                    .commit()) {
                throw new IOException("The phone could not update its saved identity.");
            }
        }
        ensureIdentity();
        // Keep the Android KeyManager from selecting the pre-release SHA256-only key when it
        // builds the client certificate chain. This alias is app-owned and no longer usable.
        if (keyStore.containsAlias(LEGACY_KEY_ALIAS)) {
            keyStore.deleteEntry(LEGACY_KEY_ALIAS);
        }
        Certificate[] chain = keyStore.getCertificateChain(KEY_ALIAS);
        if (chain == null || chain.length != 1 || !(chain[0] instanceof X509Certificate)) {
            throw new GeneralSecurityException("The Android identity certificate chain is unavailable.");
        }
        clientPin = pinOf(chain[0]);
    }

    String clientPin() {
        return clientPin;
    }

    /** Whether this exact saved pairing has been locally disconnected. */
    boolean isPaused(SavedConnection connection) {
        synchronized (socketLock) {
            if (connection == null) return false;
            if (isSavedPin(connection)) return isPausedPinLocked(connection.hostPin);
            return preferences.getBoolean(OTHER_PAUSED + connection.hostPin, false);
        }
    }

    /** Applies the persisted disconnect state before the activity restores a screen. */
    void applySavedPause(SavedConnection connection) {
        synchronized (socketLock) {
            networkPaused = isPaused(connection);
            if (networkPaused) closeActiveSocketsLocked();
        }
    }

    /** Persists a disconnect for the exact saved pairing and closes all current transports. */
    void pause(SavedConnection expected) throws IOException {
        synchronized (socketLock) {
            requireCurrentConnectionLocked(expected);
            commitPairing(preferences.edit().putString(PREF_PAUSED_PIN, expected.hostPin),
                    "The phone could not save the disconnected state.");
            networkPaused = true;
            closeActiveSocketsLocked();
        }
    }

    /** Clears the disconnect only for the exact saved pairing after an explicit reconnect. */
    void reconnect(SavedConnection expected) throws IOException {
        synchronized (socketLock) {
            requireCurrentConnectionLocked(expected);
            SharedPreferences.Editor resume = preferences.edit().remove(PREF_PAUSED_PIN);
            if (expected.hostPin.equals(preferences.getString(PREF_UNPAIR_PIN, null))) {
                resume.remove(PREF_UNPAIR_HOST).remove(PREF_UNPAIR_PORT).remove(PREF_UNPAIR_PIN);
            }
            commitPairing(resume, "The phone could not save the reconnected state.");
            networkPaused = false;
        }
    }

    /** Closes active transports without changing the saved pairing or its paused state. */
    void cancelRequests() {
        synchronized (socketLock) {
            closeActiveSocketsLocked();
        }
    }

    /** Records an unpair whose reply may be lost during an activity restart. */
    void markUnpairPending(SavedConnection expected) throws IOException {
        synchronized (socketLock) {
            requireCurrentConnectionLocked(expected);
            commitPairing(preferences.edit().putString(PREF_UNPAIR_HOST, expected.host)
                    .putInt(PREF_UNPAIR_PORT, expected.port)
                    .putString(PREF_UNPAIR_PIN, expected.hostPin),
                    "The phone could not save the unpair request.");
        }
    }

    PendingUnpair pendingUnpair() throws IOException {
        String host = preferences.getString(PREF_UNPAIR_HOST, null);
        String pin = preferences.getString(PREF_UNPAIR_PIN, null);
        int port = preferences.getInt(PREF_UNPAIR_PORT, 0);
        if (host == null && pin == null && port == 0) return null;
        if (!PairingInvite.isValidStoredEndpoint(host, port, pin)) {
            throw new IOException("The interrupted unpair record is invalid.");
        }
        return new PendingUnpair(new SavedConnection(host, port, pin));
    }

    SavedConnection savedConnection() {
        synchronized (socketLock) {
            return selectedConnection();
        }
    }

    private SavedConnection selectedConnection() {
        String host = preferences.getString(PREF_HOST, null);
        String pin = preferences.getString(PREF_PIN, null);
        int port = preferences.getInt(PREF_PORT, 0);
        if (host == null || pin == null || port < 1 || port > 65535) {
            return null;
        }
        if (!PairingInvite.isValidStoredEndpoint(host, port, pin)) {
            return null;
        }
        return new SavedConnection(host, port, pin);
    }

    /** The selected PC first, then other approved computers in stable pin order. No network access. */
    List<SavedConnection> savedComputers() {
        synchronized (socketLock) {
            SavedConnection selected = selectedConnection();
            List<SavedConnection> result = new ArrayList<>();
            for (String key : preferences.getAll().keySet()) {
                if (!key.startsWith(OTHER_HOST)) continue;
                String pin = key.substring(OTHER_HOST.length());
                String host = preferences.getString(key, null);
                if (PairingInvite.isValidStoredEndpoint(host, PairingInvite.PORT, pin)
                        && (selected == null || !pin.equals(selected.hostPin))) {
                    result.add(new SavedConnection(host, PairingInvite.PORT, pin));
                }
            }
            result.sort(Comparator.comparing(pc -> pc.hostPin));
            if (selected != null) result.add(0, selected);
            return result;
        }
    }

    /** Selects exactly the stored endpoint without reconnecting or changing its pause state. */
    void selectComputer(SavedConnection expected) throws IOException {
        synchronized (socketLock) {
            if (sameConnection(selectedConnection(), expected)) return;
            if (expected == null || !PairingInvite.isValidStoredEndpoint(expected.host, expected.port, expected.hostPin)
                    || !expected.host.equals(preferences.getString(OTHER_HOST + expected.hostPin, null))) {
                throw new IOException("The saved computer changed. Choose it again.");
            }
            if (pendingFinish() != null || pendingUnpair() != null) {
                throw new IOException("Finish the pending pairing or removal before switching computers.");
            }
            saveSelection(expected, false);
        }
    }

    /** The last name reported by this saved PC over pinned TLS, including while it is offline. */
    String computerName(SavedConnection expected) {
        synchronized (socketLock) {
            if (expected == null) return null;
            String key = isSavedPin(expected) ? PREF_COMPUTER_NAME : OTHER_NAME + expected.hostPin;
            return ComputerName.from(preferences.getString(key, null));
        }
    }

    /** Call with the data of a successful catalog read. Older PCs omit the name. */
    void rememberComputerName(SavedConnection expected, JSONObject catalog) {
        if (!catalog.has("computer_name")) return;
        Object raw = catalog.opt("computer_name");
        String name = raw instanceof String value ? ComputerName.from(value) : null;
        synchronized (socketLock) {
            if (!isSavedPin(expected) || java.util.Objects.equals(name,
                    preferences.getString(PREF_COMPUTER_NAME, null))) return;
            preferences.edit().putString(PREF_COMPUTER_NAME, name).apply();
        }
    }

    private boolean isSavedPin(SavedConnection expected) {
        return expected != null && expected.hostPin.equals(preferences.getString(PREF_PIN, null));
    }

    void remember(SavedConnection approved) throws IOException {
        synchronized (socketLock) {
            if (!PairingInvite.isValidStoredEndpoint(approved.host, approved.port, approved.hostPin)) {
                throw new IOException("The computer address or identity is invalid.");
            }
            PendingFinish finish = pendingFinish();
            PendingUnpair removal = pendingUnpair();
            if ((finish != null && !approved.hostPin.equals(finish.endpoint().hostPin))
                    || (removal != null && !approved.hostPin.equals(removal.endpoint().hostPin))) {
                throw new IOException("Finish the pending pairing or removal before adding another computer.");
            }
            saveSelection(approved, true);
        }
    }

    /** Atomically exchange the selected and inactive slots. Only fresh approval clears a pause. */
    private void saveSelection(SavedConnection next, boolean approved) throws IOException {
        SavedConnection current = selectedConnection();
        boolean paused = !approved && isPaused(next);
        SharedPreferences.Editor save = preferences.edit();
        if (current != null && !current.hostPin.equals(next.hostPin)) {
            save.putString(OTHER_HOST + current.hostPin, current.host)
                    .putString(OTHER_NAME + current.hostPin, computerName(current))
                    .putBoolean(OTHER_PAUSED + current.hostPin, isPaused(current));
        }
        save.remove(OTHER_HOST + next.hostPin).remove(OTHER_NAME + next.hostPin).remove(OTHER_PAUSED + next.hostPin)
                .putString(PREF_HOST, next.host).putInt(PREF_PORT, next.port).putString(PREF_PIN, next.hostPin)
                .putString(PREF_COMPUTER_NAME, computerName(next))
                .putString(PREF_PAUSED_PIN, paused ? next.hostPin : null);
        if (approved) {
            save.remove(PREF_FINISH_HOST).remove(PREF_FINISH_PIN).remove(PREF_FINISH_SESSION)
                    .remove(PREF_UNPAIR_HOST).remove(PREF_UNPAIR_PORT).remove(PREF_UNPAIR_PIN);
        }
        closeActiveSocketsLocked();
        commitPairing(save, "The computer selection could not be saved.");
        networkPaused = paused;
    }

    /** Called under socketLock. Android changes the in-memory map before writing to disk.
     * Restore the prior pairing and receipts on failure so a retry sees the same state. */
    private void commitPairing(SharedPreferences.Editor save, String failure) throws IOException {
        Map<String, ?> previous = preferences.getAll();
        if (save.commit()) return;
        SharedPreferences.Editor restore = preferences.edit();
        for (String key : preferences.getAll().keySet()) {
            if (!previous.containsKey(key)) restore.remove(key);
        }
        previous.forEach((key, value) -> {
            if (value instanceof String text) restore.putString(key, text);
            else if (value instanceof Integer number) restore.putInt(key, number);
            else if (value instanceof Boolean flag) restore.putBoolean(key, flag);
        });
        restore.apply();
        throw new IOException(failure);
    }

    /**
     * Persists only a newly verified address for the current computer. The host pin, phone key
     * identity and fixed phone-access port must already belong to the saved connection.
     */
    SavedConnection rememberAddress(SavedConnection expected, String host) throws IOException {
        synchronized (socketLock) {
            SavedConnection current = savedConnection();
            if (expected == null
                    || current == null
                    || !current.host.equals(expected.host)
                    || current.port != expected.port
                    || !current.hostPin.equals(expected.hostPin)) {
                throw new IOException("The saved computer changed. Try the address again.");
            }
            if (!PairingInvite.isValidStoredEndpoint(host, expected.port, expected.hostPin)) {
                throw new IllegalArgumentException("Use a private IPv4 address such as 192.168.1.20.");
            }
            commitPairing(preferences.edit().putString(PREF_HOST, host),
                    "The new computer address could not be saved.");
        }
        return new SavedConnection(host, expected.port, expected.hostPin);
    }

    /** Clears only the exact saved pairing, preserving the phone identity and other local data. */
    void forget(SavedConnection expected) throws IOException {
        synchronized (socketLock) {
            requireCurrentConnectionLocked(expected);
            String pendingPin = preferences.getString(PREF_FINISH_PIN, null);
            SharedPreferences.Editor clear = preferences.edit()
                    .remove(PREF_HOST).remove(PREF_PORT).remove(PREF_PIN)
                    .remove(PREF_PAUSED_PIN).remove(PREF_COMPUTER_NAME);
            if (expected.hostPin.equals(pendingPin)) {
                clear.remove(PREF_FINISH_HOST).remove(PREF_FINISH_PIN).remove(PREF_FINISH_SESSION);
            }
            if (expected.hostPin.equals(preferences.getString(PREF_UNPAIR_PIN, null))) {
                clear.remove(PREF_UNPAIR_HOST).remove(PREF_UNPAIR_PORT).remove(PREF_UNPAIR_PIN);
            }
            commitPairing(clear, "The phone could not forget this computer.");
            networkPaused = false;
            closeActiveSocketsLocked();
        }
    }

    /** Display label sent during explicit pairing. Some devices restrict the system name. */
    private String pairingName() {
        String configured = null;
        try {
            configured = Settings.Global.getString(settings, Settings.Global.DEVICE_NAME);
        } catch (SecurityException unavailable) {
            // The public model label is available without additional permissions.
        }
        return PhoneDisplayName.forPairing(configured, Build.MODEL);
    }

    JSONObject requestPairing(PairingInvite invite) throws Exception {
        JSONObject request = new JSONObject().put("op", "pair").put("token", invite.secret)
                .put("name", pairingName());
        return request(invite.host, invite.port, invite.hostPin, request, null, SocketUse.PAIRING);
    }

    JSONObject request(SavedConnection connection, JSONObject request) throws Exception {
        return request(connection, request, null);
    }

    JSONObject send(SavedConnection pc, JSONObject request, List<ChatAttachment> attachments) throws Exception {
        List<PhoneRequestFrame.Part> parts = new ArrayList<>(attachments.size());
        for (ChatAttachment attachment : attachments) {
            String name = attachment.name();
            parts.add(new PhoneRequestFrame.Part(attachment.bytes(), name == null ? null : JSONObject.quote(name)));
        }
        return withLocalSocket(pc.host, pc.port, pc.hostPin, null, parts.isEmpty() ? SocketUse.WORKSPACE : SocketUse.UPLOAD,
                socket -> exchange(socket, request, MAX_RESPONSE_BYTES, parts));
    }

    JSONObject request(SavedConnection connection, JSONObject request, CancellationSignal cancellation) throws Exception {
        return request(connection.host, connection.port, connection.hostPin, request, cancellation, SocketUse.WORKSPACE);
    }

    /** Sends the one-shot self-unpair command while the phone remains locally disconnected. */
    JSONObject unpair(SavedConnection expected) throws Exception {
        requireCurrentConnection(expected);
        JSONObject request = new JSONObject().put("op", "unpair");
        JSONObject response = request(expected.host, expected.port, expected.hostPin, request, null, SocketUse.MANAGE_SELECTED);
        if (!explicitTrue(response, "ok")) {
            throw new IOException(response.optString("error", "The computer did not confirm removing this phone."));
        }
        JSONObject data = response.optJSONObject("data");
        if (data == null || !explicitTrue(data, "unpaired")) {
            throw new IOException("The computer did not confirm removing this phone.");
        }
        return response;
    }

    /** Reads the catalog for an explicit connection or address check, without lifting a saved disconnect. */
    JSONObject openSavedComputer(SavedConnection expected, String host, CancellationSignal cancellation) throws Exception {
        requireCurrentConnection(expected);
        if (!PairingInvite.isValidStoredEndpoint(host, expected.port, expected.hostPin)) {
            throw new IOException("The computer address or identity is invalid.");
        }
        SavedConnection candidate = new SavedConnection(host, expected.port, expected.hostPin);
        JSONObject request = new JSONObject().put("op", "catalog");
        JSONObject response = request(candidate.host, candidate.port, candidate.hostPin, request, cancellation,
                SocketUse.MANAGE_SELECTED);
        if (Boolean.FALSE.equals(response.opt("ok")) && "phone is not admitted".equals(response.opt("error"))) {
            throw new AdmissionRequired();
        }
        return response;
    }

    private JSONObject request(String host, int port, String hostPin, JSONObject request,
            CancellationSignal cancellation, SocketUse use) throws Exception {
        return withLocalSocket(host, port, hostPin, cancellation, use,
                socket -> exchange(socket, request, MAX_RESPONSE_BYTES));
    }

    /** The selected key is provisional until the user compares the code and approves on the PC. */
    PairingAttempt beginPairing(SavedConnection endpoint) throws Exception {
        if (android.os.Build.VERSION.SDK_INT < 31) {
            throw new ConnectionFailure("Use a pairing link on this version of Android.");
        }
        return withLocalSocket(endpoint.host, endpoint.port, endpoint.hostPin, null, SocketUse.PAIRING, socket -> {
            byte[] nonce = new byte[16];
            new SecureRandom().nextBytes(nonce);
            byte[] exporter = SSLSockets.exportKeyingMaterial(socket, PairingCode.EXPORTER_LABEL, new byte[0], 32);
            try {
                JSONObject offer = pairingData(exchange(socket, new JSONObject()
                        .put("op", "pair_begin_v2")
                        .put("commit", PairingCode.commitment(nonce)), 2048));
                String session = offer.getString("session_id");
                String code = PairingCode.compare(exporter, session, offer.getString("epoch"),
                        endpoint.hostPin, clientPin, nonce, offer.getString("host_nonce"));
                JSONObject result = pairingData(exchange(socket, new JSONObject()
                        .put("op", "pair_reveal").put("guest_nonce", PairingCode.hex(nonce)), 2048));
                if (!"pending".equals(result.optString("state"))) {
                    throw new IOException("The computer did not open a pairing request.");
                }
                return new PairingAttempt(endpoint, session, code, clientPin,
                        Boolean.TRUE.equals(offer.opt("accepts_finish_name")));
            } finally {
                if (exporter != null) Arrays.fill(exporter, (byte) 0);
                Arrays.fill(nonce, (byte) 0);
            }
        });
    }

    enum PairingState { PENDING, READY, APPROVED, CANCELLED, UNAVAILABLE }

    /** A sent finish whose acknowledgement may have been lost. Restoring it permits status only. */
    record PendingFinish(SavedConnection endpoint, String session) {}

    /** A self-unpair whose final acknowledgement may be lost across an activity restart. */
    record PendingUnpair(SavedConnection endpoint) {}

    PendingFinish pendingFinish() throws IOException {
        if (!preferences.contains(PREF_FINISH_SESSION)) return null;
        String host = preferences.getString(PREF_FINISH_HOST, null);
        String pin = preferences.getString(PREF_FINISH_PIN, null);
        String session = preferences.getString(PREF_FINISH_SESSION, null);
        if (!PairingInvite.isValidStoredEndpoint(host, PairingInvite.PORT, pin) || !PairingCode.validSession(session)) {
            throw new IOException("The interrupted pairing record is invalid.");
        }
        return new PendingFinish(new SavedConnection(host, PairingInvite.PORT, pin), session);
    }

    void discardPendingFinish() {
        synchronized (socketLock) {
            preferences.edit().remove(PREF_FINISH_HOST).remove(PREF_FINISH_PIN).remove(PREF_FINISH_SESSION).apply();
        }
    }

    PairingState pairingStatus(PendingFinish pending) throws Exception {
        PendingFinish current = pendingFinish();
        if (current == null || !current.session().equals(pending.session())
                || !sameConnection(current.endpoint(), pending.endpoint()) || isPaused(pending.endpoint())) {
            throw new IOException("The pending pairing changed or was disconnected.");
        }
        return pairingRequest(pending.endpoint(), pending.session(), "pair_status", null);
    }

    PairingState pairingStatus(PairingAttempt attempt) throws Exception {
        return pairingRequest(attempt.endpoint, attempt.session, "pair_status", null);
    }

    void cancelPairing(PairingAttempt attempt) throws Exception {
        PairingState state = pairingRequest(attempt.endpoint, attempt.session, "pair_cancel", null);
        if (state != PairingState.CANCELLED && state != PairingState.UNAVAILABLE) {
            throw new IOException("The computer could not withdraw the pairing request.");
        }
    }

    /** The caller must still own the live, visible attempt when the pinned connection is ready. */
    PairingState finishPairing(PairingAttempt attempt) throws Exception {
        PairingState result = pairingRequest(attempt.endpoint, attempt.session, "pair_finish", attempt);
        if (result != PairingState.APPROVED && result != PairingState.UNAVAILABLE) {
            throw new IOException("The computer did not confirm this pairing.");
        }
        return result;
    }

    private PairingState pairingRequest(SavedConnection endpoint, String session, String operation,
            PairingAttempt finish) throws Exception {
        JSONObject request = new JSONObject().put("op", operation).put("session_id", session);
        if (finish != null && finish.acceptsName) request.put("name", pairingName());
        return withLocalSocket(endpoint.host, endpoint.port, endpoint.hostPin, null, SocketUse.PAIRING, socket -> {
            if (finish != null) {
                synchronized (socketLock) {
                    if (!finish.claimFinish()) throw new IOException("The pairing request is no longer active.");
                    commitPairing(preferences.edit().putString(PREF_FINISH_HOST, endpoint.host)
                            .putString(PREF_FINISH_PIN, endpoint.hostPin)
                            .putString(PREF_FINISH_SESSION, session),
                            "The phone could not save the pairing receipt.");
                }
            }
            JSONObject response = exchange(socket, request, 2048);
            if (Boolean.FALSE.equals(response.opt("ok"))
                    && "pairing attempt is not available".equals(response.opt("error"))) {
                return PairingState.UNAVAILABLE;
            }
            String state = pairingData(response).getString("state");
            return switch (state) {
                case "pending" -> PairingState.PENDING;
                case "ready" -> PairingState.READY;
                case "approved" -> PairingState.APPROVED;
                case "cancelled" -> PairingState.CANCELLED;
                default -> throw new IOException("The computer returned an unknown pairing state.");
            };
        });
    }

    private static JSONObject pairingData(JSONObject response) throws IOException {
        JSONObject data = response.optJSONObject("data");
        if (explicitTrue(response, "ok") && data != null) return data;
        // A discovered peer can choose any error text. Only display locally authored guidance.
        throw new ConnectionFailure(switch (response.optString("error")) {
            case "discovery pairing is not open", "discovery pairing is not available", "discovery pairing expired"
                    -> "Open Remote control on your PC and start pairing again.";
            case "discovery pairing is in use", "pairing is already waiting for approval",
                    "too many phones are waiting for approval" -> "Finish or dismiss the pending request on your PC.";
            case "phone access is stopped" -> "Turn on Remote control on your PC.";
            case "phone is already paired" -> "Update PeerSpec on your PC to pair this phone again.";
            default -> "The PC couldn’t complete pairing. Check Remote control on your PC.";
        });
    }

    private interface SocketExchange<T> { T perform(SSLSocket socket) throws Exception; }

    private <T> T withLocalSocket(String host, int port, String hostPin, CancellationSignal cancellation,
            SocketUse use, SocketExchange<T> action) throws Exception {
        try {
            return exchangeOnLocalLink(host, port, hostPin, cancellation, use, action);
        } catch (ConnectionFailure failure) {
            throw failure;
        } catch (java.net.SocketTimeoutException error) {
            throw new ConnectionFailure("The computer did not respond. Check that remote control is on.", error);
        } catch (javax.net.ssl.SSLHandshakeException error) {
            throw new ConnectionFailure("Couldn’t verify the secure connection. Check that the code is from your PC.", error);
        } catch (java.net.ConnectException error) {
            throw new ConnectionFailure("PeerSpec is unreachable. Check the computer’s local connection.", error);
        } catch (EOFException error) {
            throw new ConnectionFailure("The computer closed the connection. Try again.", error);
        } catch (GeneralSecurityException error) {
            throw new ConnectionFailure("Phone security setup failed. Reopen PeerSpec and try again.", error);
        } catch (IOException error) {
            throw new ConnectionFailure("Could not reach PeerSpec. Check the local connection and try again.", error);
        }
    }

    private <T> T exchangeOnLocalLink(String host, int port, String hostPin, CancellationSignal cancellation,
            SocketUse use, SocketExchange<T> action) throws Exception {
        long generation = beginSocketRequest(hostPin, use);
        if (cancellation != null) cancellation.throwIfCanceled();
        if (!PairingInvite.isValidStoredEndpoint(host, port, hostPin)) {
            throw new IOException("The computer address or identity is invalid.");
        }
        InetSocketAddress destination = new InetSocketAddress(HotspotNetwork.peerAddress(host), port);
        Network network = activeWifiNetwork();
        boolean wifiOnLink = network != null
                && WifiLink.admits(connectivityManager.getLinkProperties(network), host);
        HotspotNetwork.Match hotspotMatch = hotspotLinks.matchFor(host);
        if (hotspotMatch.ambiguous()) throw new ConnectionFailure(AMBIGUOUS_LOCAL_ROUTE);
        HotspotNetwork hotspot = hotspotMatch.network();
        if (wifiOnLink && hotspot != null) throw new ConnectionFailure(AMBIGUOUS_LOCAL_ROUTE);
        boolean joinedWifi = hotspot == null && network != null;
        if (!joinedWifi && hotspot == null) throw new ConnectionFailure(NO_LOCAL_ROUTE);
        SSLContext context = sslContext(hostPin);
        try (Socket plain = joinedWifi ? network.getSocketFactory().createSocket() : new Socket(Proxy.NO_PROXY)) {
            registerSocket(plain, generation);
            ScheduledFuture<?> deadline = watchSocket(plain, cancellation, use == SocketUse.UPLOAD ? 85 : 30);
            try {
                if (cancellation != null) cancellation.throwIfCanceled();
                if (hotspot != null) {
                    plain.bind(new InetSocketAddress(hotspot.localAddress(), 0));
                    requireDirectHotspotRoute(plain);
                }
                plain.connect(destination, CONNECT_TIMEOUT_MS);
                if (!plain.getInetAddress().equals(destination.getAddress())
                        || (hotspot != null && !plain.getLocalAddress().equals(hotspot.localAddress()))) {
                    throw new IOException("The selected local route changed.");
                }
                verifyLocalRoute(network, joinedWifi, hotspot, host);
                plain.setSoTimeout(READ_TIMEOUT_MS);
                try (SSLSocket socket = (SSLSocket) context.getSocketFactory().createSocket(plain, host, port, true)) {
                    socket.setSoTimeout(READ_TIMEOUT_MS);
                    socket.setEnabledProtocols(new String[]{"TLSv1.3"});
                    SSLParameters sslParameters = socket.getSSLParameters();
                    sslParameters.setApplicationProtocols(new String[]{"peerspec-phone/1"});
                    socket.setSSLParameters(sslParameters);
                    socket.startHandshake();
                    if (!"peerspec-phone/1".equals(socket.getApplicationProtocol())) {
                        throw new IOException("The computer does not support PeerSpec phone access.");
                    }
                    verifyLocalRoute(network, joinedWifi, hotspot, host);
                    return action.perform(socket);
                }
            } finally {
                if (cancellation != null) cancellation.setOnCancelListener(null);
                deadline.cancel(false);
                unregisterSocket(plain);
            }
        }
    }

    private long beginSocketRequest(String hostPin, SocketUse use) throws IOException {
        synchronized (socketLock) {
            // A queued task can start after a switch has already closed the former PC's sockets.
            if (use != SocketUse.PAIRING && (hostPin == null || !hostPin.equals(preferences.getString(PREF_PIN, null)))) {
                throw new ConnectionFailure("Choose this computer in Connections first.");
            }
            if ((use == SocketUse.WORKSPACE || use == SocketUse.UPLOAD) && (networkPaused || isPausedPinLocked(hostPin))) {
                throw new ConnectionFailure("This computer is disconnected. Tap Reconnect to continue.");
            }
            return socketGeneration;
        }
    }

    private void registerSocket(Socket socket, long generation) throws IOException {
        synchronized (socketLock) {
            // A disconnect can happen during interface lookup or TLS setup, before a socket exists.
            if (generation != socketGeneration) {
                throw new ConnectionFailure("The connection was cancelled.");
            }
            activeSockets.add(socket);
        }
    }

    private void unregisterSocket(Socket socket) {
        synchronized (socketLock) {
            activeSockets.remove(socket);
        }
    }

    private boolean isPausedPinLocked(String hostPin) {
        return hostPin != null && hostPin.equals(preferences.getString(PREF_PAUSED_PIN, null));
    }

    private void closeActiveSocketsLocked() {
        socketGeneration++;
        for (Socket socket : activeSockets) {
            try {
                socket.close();
            } catch (IOException ignored) {
                // The owning request still observes the close through its socket operation.
            }
        }
    }

    private void requireCurrentConnection(SavedConnection expected) throws IOException {
        synchronized (socketLock) {
            requireCurrentConnectionLocked(expected);
        }
    }

    private void requireCurrentConnectionLocked(SavedConnection expected) throws IOException {
        SavedConnection current = savedConnection();
        if (!sameConnection(current, expected)) {
            throw new IOException("The saved computer changed. Try again.");
        }
    }

    private static boolean sameConnection(SavedConnection first, SavedConnection second) {
        return first != null && second != null
                && first.port == second.port
                && first.host.equals(second.host)
                && first.hostPin.equals(second.hostPin);
    }

    private static boolean explicitTrue(JSONObject object, String key) {
        Object value = object.opt(key);
        return value instanceof Boolean && (Boolean) value;
    }

    /** Close this request's transport off the UI thread on cancellation or the total deadline.
     * CancellationSignal also invokes listeners installed after cancellation. */
    private static ScheduledFuture<?> watchSocket(Socket plain, CancellationSignal cancellation, int seconds) {
        Callable<Void> close = () -> {
            plain.close();
            return null;
        };
        ScheduledFuture<?> deadline = DEADLINES.schedule(close, seconds, TimeUnit.SECONDS);
        if (cancellation != null) cancellation.setOnCancelListener(() -> DEADLINES.submit(close));
        return deadline;
    }

    /** The duplicated descriptor shares socket options with the bound socket; closing it keeps
     * the original socket open. SO_DONTROUTE refuses a gateway/VPN fallback at connect time. */
    private static void requireDirectHotspotRoute(Socket plain) throws IOException {
        try (ParcelFileDescriptor duplicate = ParcelFileDescriptor.fromSocket(plain)) {
            Os.setsockoptInt(duplicate.getFileDescriptor(), OsConstants.SOL_SOCKET,
                    OsConstants.SO_DONTROUTE, 1);
        } catch (ErrnoException | UncheckedIOException error) {
            throw new ConnectionFailure("Android could not open a direct connection on this hotspot.", error);
        }
    }

    private void verifyLocalRoute(Network selectedWifi, boolean joinedWifi,
            HotspotNetwork selectedHotspot, String host) throws IOException {
        Network currentWifi = activeWifiNetwork();
        HotspotNetwork.Match hotspotMatch = hotspotLinks.matchFor(host);
        if (hotspotMatch.ambiguous()) throw new ConnectionFailure(AMBIGUOUS_LOCAL_ROUTE);
        HotspotNetwork hotspotNow = hotspotMatch.network();
        if (joinedWifi) {
            if (currentWifi == null || !selectedWifi.equals(currentWifi) || hotspotNow != null) {
                throw new IOException("The selected Wi-Fi route changed.");
            }
        } else if (selectedHotspot == null || !selectedHotspot.equals(hotspotNow)
                || (currentWifi != null
                        && WifiLink.admits(connectivityManager.getLinkProperties(currentWifi), host))) {
            throw new IOException("The selected hotspot route changed.");
        }
    }

    private static ScheduledThreadPoolExecutor socketDeadlines() {
        ScheduledThreadPoolExecutor executor = new ScheduledThreadPoolExecutor(1, runnable -> {
            Thread thread = new Thread(runnable, "PC connection deadline");
            thread.setDaemon(true);
            return thread;
        });
        executor.setRemoveOnCancelPolicy(true);
        return executor;
    }

    private static JSONObject exchange(SSLSocket socket, JSONObject request, int responseLimit) throws IOException {
        return exchange(socket, request, responseLimit, Collections.emptyList());
    }

    private static JSONObject exchange(SSLSocket socket, JSONObject request, int responseLimit,
            List<PhoneRequestFrame.Part> parts) throws IOException {
        PhoneRequestFrame.write(socket.getOutputStream(), request.toString(), parts);
        byte[] response = readFrame(socket.getInputStream(), responseLimit);
        try {
            return new JSONObject(new String(response, StandardCharsets.UTF_8));
        } catch (JSONException error) {
            throw new IOException("The computer returned an invalid response.", error);
        }
    }

    private Network activeWifiNetwork() {
        Network network = connectivityManager.getActiveNetwork();
        return network != null && WifiLink.isDirectWifi(connectivityManager.getNetworkCapabilities(network))
                ? network : null;
    }

    private SSLContext sslContext(String expectedPin) throws GeneralSecurityException {
        KeyManagerFactory keyManagers = KeyManagerFactory.getInstance(KeyManagerFactory.getDefaultAlgorithm());
        keyManagers.init(keyStore, null);
        TrustManager[] trustManagers = {new PinningTrustManager(expectedPin)};
        SSLContext context = SSLContext.getInstance("TLSv1.3");
        context.init(keyManagers.getKeyManagers(), trustManagers, new SecureRandom());
        return context;
    }

    private void ensureIdentity() throws GeneralSecurityException {
        if (keyStore.containsAlias(KEY_ALIAS)) {
            return;
        }
        KeyPairGenerator generator = KeyPairGenerator.getInstance(
                KeyProperties.KEY_ALGORITHM_EC,
                "AndroidKeyStore");
        KeyGenParameterSpec parameters = new KeyGenParameterSpec.Builder(
                KEY_ALIAS,
                KeyProperties.PURPOSE_SIGN)
                .setAlgorithmParameterSpec(new java.security.spec.ECGenParameterSpec("secp256r1"))
                .setDigests(KeyProperties.DIGEST_SHA256, KeyProperties.DIGEST_NONE)
                .setCertificateSubject(new X500Principal("CN=Peer Spec phone"))
                .setCertificateSerialNumber(java.math.BigInteger.ONE)
                .setCertificateNotBefore(new java.util.Date(System.currentTimeMillis() - TimeUnit.MINUTES.toMillis(1)))
                .setCertificateNotAfter(new java.util.Date(System.currentTimeMillis() + TimeUnit.DAYS.toMillis(3_650)))
                .build();
        generator.initialize(parameters);
        generator.generateKeyPair();
    }

    private static String pinOf(Certificate certificate) throws GeneralSecurityException {
        byte[] digest = MessageDigest.getInstance("SHA-256").digest(certificate.getPublicKey().getEncoded());
        return PairingCode.hex(digest);
    }

    private static byte[] readFrame(InputStream input, int limit) throws IOException {
        byte[] header = readExactly(input, 4);
        int length = ByteBuffer.wrap(header).order(ByteOrder.BIG_ENDIAN).getInt();
        if (length < 2 || length > limit) {
            throw new IOException("The host response is outside the allowed size.");
        }
        return readExactly(input, length);
    }

    private static byte[] readExactly(InputStream input, int length) throws IOException {
        byte[] result = new byte[length];
        int offset = 0;
        while (offset < length) {
            int count = input.read(result, offset, length - offset);
            if (count < 0) {
                throw new EOFException("The host closed the connection before its response was complete.");
            }
            offset += count;
        }
        return result;
    }

    static final class SavedConnection {
        final String host;
        final int port;
        final String hostPin;

        SavedConnection(String host, int port, String hostPin) {
            this.host = host;
            this.port = port;
            this.hostPin = hostPin;
        }
    }

    static final class PairingAttempt {
        final SavedConnection endpoint;
        final String session;
        final String code;
        final String phonePin;
        final boolean acceptsName;
        private boolean visible;
        private boolean withdrawn;
        private boolean finishSent;

        PairingAttempt(SavedConnection endpoint, String session, String code, String phonePin, boolean acceptsName) {
            this.endpoint = endpoint;
            this.session = session;
            this.code = code;
            this.phonePin = phonePin;
            this.acceptsName = acceptsName;
        }

        synchronized void setVisible(boolean visible) {
            this.visible = visible;
        }

        /** Linearizes the final wire request with navigation away from the code screen. */
        private synchronized boolean claimFinish() {
            if (!visible || withdrawn) return false;
            finishSent = true;
            return true;
        }

        synchronized boolean hasSentFinish() {
            return finishSent;
        }

        synchronized boolean withdraw() {
            if (finishSent || withdrawn) return false;
            withdrawn = true;
            return true;
        }
    }

    private static final class PinningTrustManager implements X509TrustManager {
        private final byte[] expected;

        PinningTrustManager(String expectedPin) throws GeneralSecurityException {
            if (expectedPin == null || !expectedPin.matches("[0-9a-f]{64}")) {
                throw new GeneralSecurityException("The host key pin is invalid.");
            }
            expected = PairingCode.decode(expectedPin, 32);
        }

        @Override
        public void checkClientTrusted(X509Certificate[] chain, String authType) throws java.security.cert.CertificateException {
            throw new java.security.cert.CertificateException("This phone only initiates connections.");
        }

        @Override
        public void checkServerTrusted(X509Certificate[] chain, String authType) throws java.security.cert.CertificateException {
            if (chain == null || chain.length != 1) {
                throw new java.security.cert.CertificateException("The host certificate chain is invalid.");
            }
            byte[] presented;
            try {
                presented = MessageDigest.getInstance("SHA-256").digest(chain[0].getPublicKey().getEncoded());
            } catch (GeneralSecurityException error) {
                throw new java.security.cert.CertificateException("The host certificate could not be checked.", error);
            }
            if (!MessageDigest.isEqual(expected, presented)) {
                throw new java.security.cert.CertificateException("The host key changed.");
            }
        }

        @Override
        public X509Certificate[] getAcceptedIssuers() {
            return new X509Certificate[0];
        }
    }

}
