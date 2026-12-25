package dev.gpui.mobile;

import android.app.Activity;
import android.net.nsd.NsdManager;
import android.net.nsd.NsdServiceInfo;
import android.os.Handler;
import android.os.Looper;
import java.net.Inet4Address;
import java.util.ArrayDeque;
import java.util.HashMap;
import java.util.Map;

/** Addresses are hints. Only the pairing invitation establishes trust. */
final class Nearby implements NsdManager.DiscoveryListener {
    private final NsdManager manager;
    private final Handler main = new Handler(Looper.getMainLooper());
    private final Map<String, NsdServiceInfo> seen = new HashMap<>();
    private final Map<String, String> resolved = new HashMap<>();
    private final ArrayDeque<NsdServiceInfo> waiting = new ArrayDeque<>();
    private boolean stopped;
    private boolean busy;

    Nearby(Activity activity) {
        manager = activity.getSystemService(NsdManager.class);
    }

    void start() {
        try {
            manager.discoverServices("_pwq._tcp.", NsdManager.PROTOCOL_DNS_SD, this);
        } catch (RuntimeException unavailable) {
            // Manual pairing with a full address still works.
        }
    }

    void stop() {
        stopped = true;
        try {
            manager.stopServiceDiscovery(this);
        } catch (RuntimeException unavailable) {
            // Discovery can have stopped already when a network disappears.
        }
        QuillActivity.nativeNearby("");
    }

    @Override public void onDiscoveryStarted(String type) {}
    @Override public void onStartDiscoveryFailed(String type, int error) {}
    @Override public void onDiscoveryStopped(String type) {}
    @Override public void onStopDiscoveryFailed(String type, int error) {}

    @Override public void onServiceFound(NsdServiceInfo service) {
        main.post(() -> {
            if (stopped || seen.size() >= 32) return;
            NsdServiceInfo before = seen.put(service.getServiceName(), service);
            if (before != null) waiting.remove(before);
            waiting.add(service);
            next();
        });
    }

    @Override public void onServiceLost(NsdServiceInfo service) {
        main.post(() -> {
            if (stopped) return;
            String name = service.getServiceName();
            waiting.remove(seen.remove(name));
            if (resolved.remove(name) != null) publish();
        });
    }

    private void publish() {
        QuillActivity.nativeNearby(String.join("\n", resolved.values()));
    }

    // API 26 allows just one outstanding resolution. Serialize requests, and
    // discard late callbacks from a previous network, service or activity.
    @SuppressWarnings("deprecation")
    private void next() {
        if (busy || stopped || waiting.isEmpty()) return;
        NsdServiceInfo current = waiting.remove();
        busy = true;
        try {
            manager.resolveService(current, new NsdManager.ResolveListener() {
                @Override public void onServiceResolved(NsdServiceInfo service) {
                    main.post(() -> {
                        if (stopped) return;
                        String name = current.getServiceName();
                        if (seen.get(name) == current && service.getHost() instanceof Inet4Address
                                && service.getHost().isSiteLocalAddress() && service.getPort() > 0) {
                            resolved.put(name, service.getHost().getHostAddress() + ":" + service.getPort());
                            publish();
                        }
                        busy = false;
                        next();
                    });
                }
                @Override public void onResolveFailed(NsdServiceInfo service, int error) {
                    main.post(() -> { busy = false; next(); });
                }
            });
        } catch (RuntimeException unavailable) {
            busy = false;
            next();
        }
    }
}
