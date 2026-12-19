package app.peerspec.phone.fixture;

import android.app.Activity;
import android.content.Context;
import android.content.ContextWrapper;
import android.content.SharedPreferences;

import org.json.JSONObject;

import java.io.IOException;
import java.lang.reflect.Constructor;
import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Method;
import java.lang.reflect.Proxy;
import java.net.Socket;
import java.util.List;

/** Exercises the production pairing store and request fence without touching real pairings or dialing a PC. */
final class ComputerStoreFixture {
    private static final String STORE = "saved-computers-fixture";
    private static final String FIRST = "ab".repeat(32);
    private static final String SECOND = "cd".repeat(32);
    private final Activity app;
    private final Context isolated;
    private final Object links;
    private final Class<?> endpoint;
    private final Constructor<?> create;
    private boolean failNextCommit;

    ComputerStoreFixture(Activity app) throws Exception {
        this.app = app;
        isolated = new ContextWrapper(app) {
            @Override public SharedPreferences getSharedPreferences(String name, int mode) {
                return simulateFailedDiskWrite(app.getSharedPreferences(STORE, mode));
            }
        };
        links = NearbyRunner.field(app, "hotspotLinks").get(app);
        Class<?> client = NearbyRunner.field(app, "client").getType();
        endpoint = app.getClassLoader().loadClass("app.peerspec.phone.PhoneClient$SavedConnection");
        create = client.getDeclaredConstructor(Context.class, links.getClass());
        create.setAccessible(true);
    }

    // Android publishes an editor's changes to readers before it knows whether disk I/O succeeded.
    // Exercise that boundary using the real isolated store, including chained editor calls.
    private SharedPreferences simulateFailedDiskWrite(SharedPreferences store) {
        ClassLoader loader = app.getClassLoader();
        return (SharedPreferences) Proxy.newProxyInstance(loader, new Class<?>[]{SharedPreferences.class},
                (proxy, operation, args) -> {
                    if (!operation.getName().equals("edit")) return operation.invoke(store, args);
                    SharedPreferences.Editor editor = store.edit();
                    return Proxy.newProxyInstance(loader, new Class<?>[]{SharedPreferences.Editor.class},
                            (chain, edit, values) -> {
                                if (edit.getName().equals("commit") && failNextCommit) {
                                    failNextCommit = false;
                                    editor.apply();
                                    return false;
                                }
                                Object result = edit.invoke(editor, values);
                                return result == editor ? chain : result;
                            });
                });
    }

    private void failWrite(Object client, Method action, Object... args) throws Exception {
        SharedPreferences prefs = app.getSharedPreferences(STORE, Context.MODE_PRIVATE);
        var before = prefs.getAll();
        failNextCommit = true;
        refuse(action, client, args);
        check(!failNextCommit && before.equals(prefs.getAll()),
                "Failed " + action.getName() + " left pairing state changed in memory");
    }

    void run() throws Exception {
        app.deleteSharedPreferences(STORE);
        try {
            SharedPreferences prefs = app.getSharedPreferences(STORE, Context.MODE_PRIVATE);
            check(prefs.edit().putInt("identity_version", 2)
                    .putString("host", "192.168.56.1").putInt("port", 37841)
                    .putString("pin", FIRST).putString("computer_name", "Laptop")
                    .putString("paused_pin", FIRST).commit(), "Could not seed the single-PC store");
            Object client = create.newInstance(isolated, links);
            Object first = call(client, "savedConnection");
            check(first != null && computers(client).size() == 1 && paused(client, first), "Lost original PC");
            Object second = pc("192.168.56.2", SECOND);
            change(client, "remember", second);
            method(client, "rememberComputerName", endpoint, JSONObject.class)
                    .invoke(client, second, new JSONObject().put("computer_name", "Studio"));

            client = create.newInstance(isolated, links);
            check(computers(client).size() == 2 && "Laptop".equals(name(client, first))
                    && "Studio".equals(name(client, second)), "Names did not survive reopening");
            check(paused(client, first) && !paused(client, second), "Pause crossed PC identities");
            refuse(method(client, "forget", endpoint), client, first);
            refuse(method(client, "selectComputer", endpoint), client, pc("192.168.56.3", FIRST));

            Class<?> use = app.getClassLoader().loadClass("app.peerspec.phone.PhoneClient$SocketUse");
            var workspace = use.getDeclaredField("WORKSPACE");
            workspace.setAccessible(true);
            Method begin = method(client, "beginSocketRequest", String.class, use);
            failWrite(client, method(client, "pause", endpoint), second);
            failWrite(client, method(client, "selectComputer", endpoint), first);
            long generation = (Long) begin.invoke(client, SECOND, workspace.get(null));
            Method register = method(client, "registerSocket", Socket.class, long.class);
            try (Socket active = new Socket(); Socket pending = new Socket()) {
                register.invoke(client, active, generation);
                change(client, "selectComputer", first);
                check(active.isClosed(), "Switch kept a socket open");
                refuse(register, client, pending, generation);
                refuse(begin, client, SECOND, workspace.get(null));
                refuse(begin, client, FIRST, workspace.get(null));
            }
            failWrite(client, method(client, "markUnpairPending", endpoint), first);
            change(client, "markUnpairPending", first);
            failWrite(client, method(client, "reconnect", endpoint), first);
            refuse(begin, client, FIRST, workspace.get(null));
            change(client, "reconnect", first);
            begin.invoke(client, FIRST, workspace.get(null));
            failWrite(client, method(client, "rememberAddress", endpoint, String.class), first, "192.168.56.4");
            Object moved = method(client, "rememberAddress", endpoint, String.class)
                    .invoke(client, first, "192.168.56.4");
            change(client, "selectComputer", second);
            refuse(method(client, "selectComputer", endpoint), client, first);
            change(client, "markUnpairPending", second);
            refuse(method(client, "selectComputer", endpoint), client, moved);
            failWrite(client, method(client, "forget", endpoint), second);
            change(client, "forget", second);
            client = create.newInstance(isolated, links);
            check(call(client, "savedConnection") == null && computers(client).size() == 1,
                    "Forgetting selected another PC or removed both");
            change(client, "selectComputer", moved);
            check("Laptop".equals(name(client, moved)) && !paused(client, moved), "Wrong PC after reselect");
            change(client, "remember", second);
            change(client, "remember", second);
            check(computers(client).size() == 2, "Re-pair created duplicate pins");
            check(prefs.edit().putInt("identity_version", 1).commit(), "Could not seed identity change");
            client = create.newInstance(isolated, links);
            check(computers(client).isEmpty(), "Old approvals survived an identity change");
        } finally {
            app.deleteSharedPreferences(STORE);
        }
    }

    private Object pc(String host, String pin) throws Exception {
        var constructor = endpoint.getDeclaredConstructor(String.class, int.class, String.class);
        constructor.setAccessible(true);
        return constructor.newInstance(host, 37841, pin);
    }

    private static Method method(Object client, String name, Class<?>... parameters) throws Exception {
        Method method = client.getClass().getDeclaredMethod(name, parameters);
        method.setAccessible(true);
        return method;
    }

    private static Object call(Object client, String name) throws Exception {
        return method(client, name).invoke(client);
    }

    private static List<?> computers(Object client) throws Exception {
        return (List<?>) call(client, "savedComputers");
    }

    private Object change(Object client, String action, Object computer) throws Exception {
        return method(client, action, endpoint).invoke(client, computer);
    }

    private boolean paused(Object client, Object computer) throws Exception {
        return (Boolean) change(client, "isPaused", computer);
    }

    private String name(Object client, Object computer) throws Exception {
        return (String) change(client, "computerName", computer);
    }

    private static void refuse(Method action, Object receiver, Object... args) throws Exception {
        try {
            action.invoke(receiver, args);
        } catch (InvocationTargetException failure) {
            if (failure.getCause() instanceof IOException) return;
            throw failure;
        }
        throw new IllegalStateException("Expected refusal of " + action.getName());
    }

    private static void check(boolean ok, String message) {
        if (!ok) throw new IllegalStateException(message);
    }
}
