package app.phonelink;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.app.Service;
import android.content.BroadcastReceiver;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.content.pm.PackageManager;
import android.content.pm.ServiceInfo;
import android.database.ContentObserver;
import android.media.AudioAttributes;
import android.media.AudioManager;
import android.media.Ringtone;
import android.media.RingtoneManager;
import android.net.Uri;
import android.net.wifi.WifiManager;
import android.os.BatteryManager;
import android.os.Build;
import android.os.Bundle;
import android.os.Handler;
import android.os.IBinder;
import android.os.Looper;
import android.provider.Settings;
import android.telecom.TelecomManager;

import org.json.JSONArray;
import org.json.JSONObject;

import java.io.BufferedReader;
import java.io.ByteArrayOutputStream;
import java.io.InputStream;
import java.io.InputStreamReader;
import java.net.DatagramPacket;
import java.net.DatagramSocket;
import java.net.InetAddress;
import java.net.InetSocketAddress;
import java.net.ServerSocket;
import java.net.Socket;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

import javax.net.ssl.SSLSocket;
import javax.net.ssl.SSLSocketFactory;

/** Service permanent : decouverte du PC, connexion chiffree, appairage et echange des paquets. */
public class LinkService extends Service {
    static final String ACTION_ACCEPT = "app.phonelink.ACCEPT_PAIR";
    static final String ACTION_REJECT = "app.phonelink.REJECT_PAIR";
    static final String ACTION_STOP_RING = "app.phonelink.STOP_RING";
    static final String CH_SERVICE = "service";
    static final String CH_ALERTS = "alerts";

    static volatile LinkService instance;

    /** Etat d'un PC connu (pour l'ecran de l'application). */
    static final class Peer {
        String id, name, ip;
        boolean connected;
        String pair = "none"; // none | requested_by_us | requested_by_peer | paired
        String fp = "";
    }

    final Map<String, Link> links = new ConcurrentHashMap<>();
    final Map<String, Peer> peers = new ConcurrentHashMap<>();
    private final ExecutorService pool = Executors.newCachedThreadPool();
    private final Handler main = new Handler(Looper.getMainLooper());
    private volatile boolean running;
    private int tcpPort;
    private ServerSocket server;
    private DatagramSocket udp;
    private WifiManager.MulticastLock mcast;
    private BroadcastReceiver battery;
    private int lastCharge = -1;
    private boolean lastCharging;
    private ContentObserver smsObserver;
    private ContentObserver contactsObserver;
    private final Runnable contactsPush = () -> pool.execute(() -> Contacts.send(this, null));
    private long lastSmsId = -1;
    private Ringtone ring;
    volatile String lastDialed = "";

    static void start(Context c) {
        Intent i = new Intent(c, LinkService.class);
        c.startForegroundService(i);
    }

    @Override
    public IBinder onBind(Intent intent) {
        return null;
    }

    @Override
    public void onCreate() {
        super.onCreate();
        instance = this;
        createChannels();
        Notification n = new Notification.Builder(this, CH_SERVICE)
                .setSmallIcon(R.drawable.ic_launcher)
                .setContentTitle("PhoneLink")
                .setContentText(L.t("Prêt à se connecter au PC"))
                .setContentIntent(PendingIntent.getActivity(this, 0, new Intent(this, MainActivity.class),
                        PendingIntent.FLAG_IMMUTABLE))
                .setOngoing(true)
                .build();
        startForeground(1, n, ServiceInfo.FOREGROUND_SERVICE_TYPE_CONNECTED_DEVICE);

        WifiManager wm = (WifiManager) getApplicationContext().getSystemService(Context.WIFI_SERVICE);
        if (wm != null) {
            mcast = wm.createMulticastLock("phonelink");
            mcast.setReferenceCounted(false);
            mcast.acquire();
        }
        running = true;
        pool.execute(this::serverLoop);
        pool.execute(this::udpLoop);
        pool.execute(this::announceLoop);
        registerBattery();
        registerSmsObserver();
        registerContactsObserver();
    }

    @Override
    public int onStartCommand(Intent intent, int flags, int startId) {
        if (intent != null && intent.getAction() != null) {
            String id = intent.getStringExtra("id");
            switch (intent.getAction()) {
                case ACTION_ACCEPT:
                    if (id != null) acceptPair(id);
                    break;
                case ACTION_REJECT:
                    if (id != null) rejectPair(id);
                    break;
                case ACTION_STOP_RING:
                    stopRing();
                    break;
            }
        }
        return START_STICKY;
    }

    @Override
    public void onDestroy() {
        running = false;
        instance = null;
        for (Link l : links.values()) l.close();
        try { if (server != null) server.close(); } catch (Exception ignored) {}
        try { if (udp != null) udp.close(); } catch (Exception ignored) {}
        if (mcast != null) mcast.release();
        if (battery != null) unregisterReceiver(battery);
        if (smsObserver != null) getContentResolver().unregisterContentObserver(smsObserver);
        if (contactsObserver != null) getContentResolver().unregisterContentObserver(contactsObserver);
        stopRing();
        pool.shutdownNow();
        super.onDestroy();
    }

    private void createChannels() {
        NotificationManager nm = getSystemService(NotificationManager.class);
        NotificationChannel s = new NotificationChannel(CH_SERVICE, L.t("Connexion au PC"), NotificationManager.IMPORTANCE_MIN);
        s.setShowBadge(false);
        nm.createNotificationChannel(s);
        nm.createNotificationChannel(new NotificationChannel(CH_ALERTS, L.t("Demandes du PC"), NotificationManager.IMPORTANCE_HIGH));
    }

    // ============================================================ reseau
    private void serverLoop() {
        try {
            Tls.ensureKey(Proto.deviceId(this));
        } catch (Exception e) {
            alert(L.t("Erreur de sécurité"), L.t("Impossible de créer la clé de chiffrement : ") + e.getMessage(), 9);
            return;
        }
        for (int p = Proto.TCP_MIN; p <= Proto.TCP_MAX && server == null; p++) {
            try {
                ServerSocket s = new ServerSocket();
                s.setReuseAddress(true);
                s.bind(new InetSocketAddress(p));
                server = s;
                tcpPort = p;
            } catch (Exception ignored) {
            }
        }
        if (server == null) return;
        while (running) {
            try {
                final Socket s = server.accept();
                pool.execute(() -> incoming(s));
            } catch (Exception e) {
                if (!running) return;
            }
        }
    }

    private void udpLoop() {
        try {
            DatagramSocket s = new DatagramSocket(null);
            s.setReuseAddress(true);
            s.setBroadcast(true);
            s.bind(new InetSocketAddress(Proto.UDP_PORT));
            udp = s;
        } catch (Exception e) {
            try {
                udp = new DatagramSocket();
                udp.setBroadcast(true);
            } catch (Exception ignored) {
                return;
            }
        }
        byte[] buf = new byte[65536];
        while (running) {
            try {
                DatagramPacket dp = new DatagramPacket(buf, buf.length);
                udp.receive(dp);
                JSONObject p = new JSONObject(new String(dp.getData(), 0, dp.getLength(), StandardCharsets.UTF_8).trim());
                if (!"kdeconnect.identity".equals(p.optString("type"))) continue;
                JSONObject b = p.optJSONObject("body");
                if (b == null) continue;
                String id = b.optString("deviceId");
                if (id.isEmpty() || id.equals(Proto.deviceId(this)) || links.containsKey(id)) continue;
                final InetAddress from = dp.getAddress();
                final int port = b.optInt("tcpPort", Proto.TCP_MIN);
                final JSONObject ident = p;
                pool.execute(() -> outgoing(from, port, ident));
            } catch (Exception e) {
                if (!running) return;
            }
        }
    }

    /** Diffuse notre identite tant qu'aucun PC n'est connecte. */
    private void announceLoop() {
        while (running) {
            try {
                if (links.isEmpty() && udp != null && tcpPort != 0) {
                    byte[] d = (Proto.identity(this, tcpPort).toString() + "\n").getBytes(StandardCharsets.UTF_8);
                    udp.send(new DatagramPacket(d, d.length, InetAddress.getByName("255.255.255.255"), Proto.UDP_PORT));
                    for (Peer p : peers.values()) {
                        if (p.ip != null) {
                            udp.send(new DatagramPacket(d, d.length, InetAddress.getByName(p.ip), Proto.UDP_PORT));
                        }
                    }
                }
                Thread.sleep(links.isEmpty() ? 4000 : 15000);
            } catch (InterruptedException e) {
                return;
            } catch (Exception ignored) {
            }
        }
    }

    private static String readPlainLine(InputStream in) throws Exception {
        ByteArrayOutputStream b = new ByteArrayOutputStream();
        int c;
        while ((c = in.read()) != -1) {
            if (c == '\n') break;
            b.write(c);
            if (b.size() > 65536) throw new Exception("identité trop longue");
        }
        if (c == -1 && b.size() == 0) throw new Exception("fermé");
        return b.toString("UTF-8");
    }

    /** Le PC s'est connecte a nous : il envoie son identite, puis nous sommes client TLS. */
    private void incoming(Socket s) {
        try {
            s.setSoTimeout(10000);
            JSONObject ident = new JSONObject(readPlainLine(s.getInputStream()));
            if (!"kdeconnect.identity".equals(ident.optString("type"))) throw new Exception("paquet inattendu");
            SSLSocketFactory f = Tls.context().getSocketFactory();
            SSLSocket ssl = (SSLSocket) f.createSocket(s, s.getInetAddress().getHostAddress(), s.getPort(), true);
            ssl.setUseClientMode(true);
            ssl.startHandshake();
            finish(ssl, ident);
        } catch (Exception e) {
            try { s.close(); } catch (Exception ignored) {}
        }
    }

    /** Nous avons recu l'annonce du PC : nous nous connectons et sommes serveur TLS. */
    private void outgoing(InetAddress ip, int port, JSONObject ident) {
        Socket s = new Socket();
        try {
            s.connect(new InetSocketAddress(ip, port), 5000);
            s.setSoTimeout(10000);
            s.getOutputStream().write((Proto.identity(this, tcpPort).toString() + "\n").getBytes(StandardCharsets.UTF_8));
            SSLSocketFactory f = Tls.context().getSocketFactory();
            SSLSocket ssl = (SSLSocket) f.createSocket(s, ip.getHostAddress(), port, true);
            ssl.setUseClientMode(false);
            ssl.setNeedClientAuth(true);
            ssl.startHandshake();
            finish(ssl, ident);
        } catch (Exception e) {
            try { s.close(); } catch (Exception ignored) {}
        }
    }

    private void finish(SSLSocket ssl, JSONObject ident) throws Exception {
        BufferedReader in = Link.reader(ssl);
        JSONObject body = ident.getJSONObject("body");
        if (body.optInt("protocolVersion", 7) >= 8) {
            ssl.getOutputStream().write((Proto.identity(this, tcpPort).toString() + "\n").getBytes(StandardCharsets.UTF_8));
            ssl.getOutputStream().flush();
            String line = in.readLine();
            if (line != null) {
                JSONObject p = new JSONObject(line);
                if ("kdeconnect.identity".equals(p.optString("type"))) body = p.getJSONObject("body");
            }
        }
        ssl.setSoTimeout(0);
        String id = body.optString("deviceId");
        String name = body.optString("deviceName", id);
        if (id.isEmpty() || id.equals(Proto.deviceId(this))) {
            ssl.close();
            return;
        }
        String fp = Tls.fingerprint(ssl.getSession().getPeerCertificates()[0]);
        Link link = new Link(id, name, fp, ssl, in);
        Link old = links.put(id, link);
        if (old != null) old.close();

        Peer peer = peers.get(id);
        if (peer == null) {
            peer = new Peer();
            peer.id = id;
            peers.put(id, peer);
        }
        peer.name = name;
        peer.ip = link.addr.getHostAddress();
        peer.connected = true;
        peer.fp = fp;
        peer.pair = Proto.isTrusted(this, id, fp) ? "paired" : "none";
        updateServiceNotification();
        if (peer.pair.equals("paired")) onPaired(link);

        try {
            String line;
            while ((line = link.readLine()) != null) {
                if (line.trim().isEmpty()) continue;
                try {
                    handle(link, new JSONObject(line));
                } catch (Exception ignored) {
                }
            }
        } catch (Exception ignored) {
        }
        link.close();
        if (links.get(id) == link) {
            links.remove(id);
            peer.connected = false;
            if (!"paired".equals(peer.pair)) peer.pair = "none";
            updateServiceNotification();
            ScreenService.stopIfFor(id);
        }
    }

    void updateServiceNotification() {
        StringBuilder sb = new StringBuilder();
        for (Link l : links.values()) {
            Peer p = peers.get(l.id);
            if (p != null && "paired".equals(p.pair)) sb.append(sb.length() > 0 ? ", " : "").append(l.name);
        }
        String text = sb.length() > 0 ? L.t("Connecté à ") + sb : L.t("Recherche du PC...");
        Notification n = new Notification.Builder(this, CH_SERVICE)
                .setSmallIcon(R.drawable.ic_launcher)
                .setContentTitle("PhoneLink")
                .setContentText(text)
                .setContentIntent(PendingIntent.getActivity(this, 0, new Intent(this, MainActivity.class),
                        PendingIntent.FLAG_IMMUTABLE))
                .setOngoing(true)
                .build();
        getSystemService(NotificationManager.class).notify(1, n);
    }

    // ============================================================ envoi
    boolean isPaired(String id) {
        Peer p = peers.get(id);
        return p != null && "paired".equals(p.pair);
    }

    void sendTo(String id, JSONObject pkt) {
        Link l = links.get(id);
        if (l != null) l.send(pkt);
    }

    /** Envoie a tous les PC appaires et connectes. */
    static void broadcast(JSONObject pkt) {
        LinkService s = instance;
        if (s == null || pkt == null) return;
        for (Link l : s.links.values()) {
            if (s.isPaired(l.id)) l.send(pkt);
        }
    }

    // ============================================================ appairage
    void requestPair(String id) {
        Peer p = peers.get(id);
        if (p == null || !links.containsKey(id)) return;
        p.pair = "requested_by_us";
        sendTo(id, Proto.packet("kdeconnect.pair", Proto.obj("pair", true, "timestamp", System.currentTimeMillis() / 1000)));
        main.postDelayed(() -> {
            if ("requested_by_us".equals(p.pair)) p.pair = "none";
        }, 30000);
    }

    void acceptPair(String id) {
        Peer p = peers.get(id);
        Link l = links.get(id);
        getSystemService(NotificationManager.class).cancel(id.hashCode());
        if (p == null || l == null) return;
        l.send(Proto.packet("kdeconnect.pair", Proto.obj("pair", true, "timestamp", System.currentTimeMillis() / 1000)));
        setPaired(l, p);
    }

    void rejectPair(String id) {
        getSystemService(NotificationManager.class).cancel(id.hashCode());
        Peer p = peers.get(id);
        if (p != null) p.pair = "none";
        sendTo(id, Proto.packet("kdeconnect.pair", Proto.obj("pair", false)));
    }

    void unpair(String id) {
        sendTo(id, Proto.packet("kdeconnect.pair", Proto.obj("pair", false)));
        Proto.removeTrusted(this, id);
        Peer p = peers.get(id);
        if (p != null) p.pair = "none";
        updateServiceNotification();
    }

    private void setPaired(Link l, Peer p) {
        p.pair = "paired";
        Proto.setTrusted(this, l.id, l.name, l.fingerprint);
        updateServiceNotification();
        onPaired(l);
    }

    private void onPaired(Link l) {
        sendBattery(true);
        pool.execute(() -> Contacts.send(this, l));
    }

    private void onPairPacket(Link l, boolean pair) {
        Peer p = peers.get(l.id);
        if (p == null) return;
        if (pair) {
            switch (p.pair) {
                case "requested_by_us":
                    setPaired(l, p);
                    break;
                case "paired":
                    l.send(Proto.packet("kdeconnect.pair", Proto.obj("pair", true, "timestamp", System.currentTimeMillis() / 1000)));
                    break;
                default:
                    p.pair = "requested_by_peer";
                    notifyPairRequest(l);
            }
        } else {
            Proto.removeTrusted(this, l.id);
            p.pair = "none";
            updateServiceNotification();
        }
    }

    private void notifyPairRequest(Link l) {
        Intent acc = new Intent(this, LinkService.class).setAction(ACTION_ACCEPT).putExtra("id", l.id);
        Intent rej = new Intent(this, LinkService.class).setAction(ACTION_REJECT).putExtra("id", l.id);
        Notification n = new Notification.Builder(this, CH_ALERTS)
                .setSmallIcon(R.drawable.ic_launcher)
                .setContentTitle(L.t("Appairage demandé"))
                .setContentText(l.name + L.t(" veut se connecter à ce téléphone"))
                .setContentIntent(PendingIntent.getActivity(this, 1, new Intent(this, MainActivity.class), PendingIntent.FLAG_IMMUTABLE))
                .addAction(new Notification.Action.Builder(null, L.t("Accepter"),
                        PendingIntent.getService(this, 2, acc, PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT)).build())
                .addAction(new Notification.Action.Builder(null, L.t("Refuser"),
                        PendingIntent.getService(this, 3, rej, PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT)).build())
                .setAutoCancel(true)
                .build();
        getSystemService(NotificationManager.class).notify(l.id.hashCode(), n);
    }

    // ============================================================ paquets recus
    private void handle(Link l, JSONObject p) {
        String type = p.optString("type");
        JSONObject b = p.optJSONObject("body");
        if (b == null) b = new JSONObject();
        if ("kdeconnect.identity".equals(type)) return;
        if ("kdeconnect.pair".equals(type)) {
            onPairPacket(l, b.optBoolean("pair"));
            return;
        }
        if (!isPaired(l.id)) return;
        final JSONObject body = b;
        switch (type) {
            case "kdeconnect.ping":
                alert("Ping", L.t("Ping reçu de ") + l.name, 4);
                break;
            case "kdeconnect.notification.request":
                if (body.has("cancel")) NotifListener.dismiss(body.optString("cancel"));
                else if (body.optBoolean("request")) NotifListener.sendAll();
                break;
            case "kdeconnect.notification.reply":
                NotifListener.reply(body.optString("requestReplyId"), body.optString("message"));
                break;
            case "kdeconnect.notification.action":
                NotifListener.action(body.optString("key"), body.optString("action"));
                break;
            case "kdeconnect.sms.request":
                pool.execute(() -> sendSms(body));
                break;
            case "kdeconnect.sms.request_conversations":
                pool.execute(() -> l.send(Sms.packet(Sms.conversations(this, 60))));
                break;
            case "kdeconnect.sms.request_conversation":
                pool.execute(() -> l.send(Sms.packet(Sms.thread(this, body.optLong("threadID"), body.optInt("numberToRequest", 100)))));
                break;
            case "kdeconnect.telephony.request_mute":
                muteRinger();
                break;
            case "kdeconnect.findmyphone.request":
                main.post(this::startRing);
                break;
            case "kdeconnect.clipboard":
            case "kdeconnect.clipboard.connect":
                final String text = body.optString("content");
                if (!text.isEmpty()) main.post(() -> {
                    ClipboardManager cm = getSystemService(ClipboardManager.class);
                    if (cm != null) cm.setPrimaryClip(ClipData.newPlainText("PhoneLink", text));
                });
                break;
            case "phonelink.call":
                handleCall(body);
                break;
            case "phonelink.screen.start":
                requestScreen(l, body);
                break;
            case "phonelink.screen.stop":
                ScreenService.pause();
                break;
            case "phonelink.input":
                InputService.handle(body);
                break;
            case "phonelink.update.available":
                pool.execute(() -> Updater.run(this, body));
                break;
            case "phonelink.contacts.request":
                pool.execute(() -> Contacts.send(this, l));
                break;
        }
    }

    // ============================================================ SMS
    private void sendSms(JSONObject b) {
        String number = b.optString("phoneNumber");
        JSONArray addrs = b.optJSONArray("addresses");
        if (number.isEmpty() && addrs != null && addrs.length() > 0) {
            JSONObject a = addrs.optJSONObject(0);
            if (a != null) number = a.optString("address");
        }
        String text = b.optString("messageBody");
        if (number.isEmpty() || text.isEmpty()) return;
        try {
            Sms.send(this, number, text);
        } catch (Exception e) {
            alert(L.t("SMS non envoyé"), e.getMessage() == null ? L.t("Autorisation SMS manquante") : e.getMessage(), 5);
        }
    }

    private void registerSmsObserver() {
        if (checkSelfPermission(android.Manifest.permission.READ_SMS) != PackageManager.PERMISSION_GRANTED) return;
        lastSmsId = Sms.latestId(this);
        smsObserver = new ContentObserver(main) {
            @Override
            public void onChange(boolean selfChange) {
                pool.execute(() -> {
                    JSONArray news = Sms.since(LinkService.this, lastSmsId);
                    if (news.length() == 0) return;
                    for (int i = 0; i < news.length(); i++) {
                        lastSmsId = Math.max(lastSmsId, news.optJSONObject(i).optLong("_id"));
                    }
                    broadcast(Sms.packet(news));
                });
            }
        };
        getContentResolver().registerContentObserver(Uri.parse("content://sms"), true, smsObserver);
    }

    private void registerContactsObserver() {
        if (checkSelfPermission(android.Manifest.permission.READ_CONTACTS) != PackageManager.PERMISSION_GRANTED) return;
        contactsObserver = new ContentObserver(main) {
            @Override
            public void onChange(boolean selfChange) {
                // regroupe les modifications successives
                main.removeCallbacks(contactsPush);
                main.postDelayed(contactsPush, 8000);
            }
        };
        getContentResolver().registerContentObserver(android.provider.ContactsContract.Contacts.CONTENT_URI, true, contactsObserver);
    }

    /** Appele par l'ecran d'accueil quand les autorisations changent. */
    void refreshPermissions() {
        if (smsObserver == null) registerSmsObserver();
        if (contactsObserver == null) {
            registerContactsObserver();
            if (contactsObserver != null) contactsPush.run();
        }
    }

    // ============================================================ appels
    private void handleCall(JSONObject b) {
        TelecomManager tm = getSystemService(TelecomManager.class);
        try {
            switch (b.optString("action")) {
                case "dial":
                    String number = b.optString("number").trim();
                    if (number.isEmpty()) return;
                    lastDialed = number;
                    tm.placeCall(Uri.fromParts("tel", number, null), new Bundle());
                    break;
                case "answer":
                    tm.acceptRingingCall();
                    break;
                case "hangup":
                    tm.endCall();
                    break;
            }
        } catch (SecurityException e) {
            alert(L.t("Appel impossible"), L.t("Autorisez « Téléphone » dans PhoneLink"), 6);
        } catch (Exception ignored) {
        }
    }

    private void muteRinger() {
        try {
            AudioManager am = getSystemService(AudioManager.class);
            am.adjustStreamVolume(AudioManager.STREAM_RING, AudioManager.ADJUST_MUTE, 0);
            main.postDelayed(() -> {
                try { am.adjustStreamVolume(AudioManager.STREAM_RING, AudioManager.ADJUST_UNMUTE, 0); } catch (Exception ignored) {}
            }, 60000);
        } catch (Exception ignored) {
        }
    }

    // ============================================================ batterie
    private void registerBattery() {
        battery = new BroadcastReceiver() {
            @Override
            public void onReceive(Context c, Intent i) {
                sendBattery(false);
            }
        };
        registerReceiver(battery, new IntentFilter(Intent.ACTION_BATTERY_CHANGED));
    }

    private void sendBattery(boolean force) {
        Intent i = registerReceiver(null, new IntentFilter(Intent.ACTION_BATTERY_CHANGED));
        if (i == null) return;
        int level = i.getIntExtra(BatteryManager.EXTRA_LEVEL, -1);
        int scale = i.getIntExtra(BatteryManager.EXTRA_SCALE, 100);
        int status = i.getIntExtra(BatteryManager.EXTRA_STATUS, -1);
        boolean charging = status == BatteryManager.BATTERY_STATUS_CHARGING || status == BatteryManager.BATTERY_STATUS_FULL;
        int pct = scale > 0 ? level * 100 / scale : level;
        if (!force && pct == lastCharge && charging == lastCharging) return;
        boolean low = pct <= 15 && !charging && lastCharge > 15;
        lastCharge = pct;
        lastCharging = charging;
        broadcast(Proto.packet("kdeconnect.battery",
                Proto.obj("currentCharge", pct, "isCharging", charging, "thresholdEvent", low ? 1 : 0)));
    }

    // ============================================================ faire sonner
    private void startRing() {
        stopRing();
        try {
            AudioManager am = getSystemService(AudioManager.class);
            am.setStreamVolume(AudioManager.STREAM_ALARM, am.getStreamMaxVolume(AudioManager.STREAM_ALARM), 0);
            Uri u = RingtoneManager.getDefaultUri(RingtoneManager.TYPE_RINGTONE);
            ring = RingtoneManager.getRingtone(this, u);
            ring.setAudioAttributes(new AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_ALARM).build());
            ring.setLooping(true);
            ring.play();
        } catch (Exception ignored) {
        }
        Intent stop = new Intent(this, LinkService.class).setAction(ACTION_STOP_RING);
        PendingIntent pi = PendingIntent.getService(this, 7, stop, PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT);
        Notification n = new Notification.Builder(this, CH_ALERTS)
                .setSmallIcon(R.drawable.ic_launcher)
                .setContentTitle(L.t("Le PC fait sonner ce téléphone"))
                .setContentText(L.t("Touchez pour arrêter"))
                .setContentIntent(pi)
                .setDeleteIntent(pi)
                .addAction(new Notification.Action.Builder(null, L.t("Arrêter"), pi).build())
                .build();
        getSystemService(NotificationManager.class).notify(7, n);
        main.postDelayed(this::stopRing, 60000);
    }

    void stopRing() {
        if (ring != null) {
            try { ring.stop(); } catch (Exception ignored) {}
            ring = null;
        }
        NotificationManager nm = getSystemService(NotificationManager.class);
        if (nm != null) nm.cancel(7);
    }

    // ============================================================ ecran
    private void requestScreen(Link l, JSONObject b) {
        ScreenService.Request r = new ScreenService.Request();
        r.pcId = l.id;
        r.host = l.addr.getHostAddress();
        r.port = b.optInt("port");
        r.maxSize = b.optInt("maxSize", 1280);
        r.bitrate = b.optInt("bitrate", 8_000_000);
        r.fps = b.optInt("fps", 60);
        r.audio = b.optBoolean("audio", false);
        r.expectedFp = l.fingerprint;
        // Capture deja autorisee et ouverte : affichage direct, sans redemander.
        if (ScreenService.tryStartDirect(r)) return;
        ScreenService.pending = r;
        l.send(Proto.packet("phonelink.screen.status", Proto.obj("state", "consent")));

        Intent act = new Intent(this, ProjectionActivity.class).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
        if (Settings.canDrawOverlays(this)) {
            try {
                startActivity(act);
                return;
            } catch (Exception ignored) {
            }
        }
        // Sans l'autorisation "afficher par-dessus", Android interdit d'ouvrir un ecran depuis l'arriere-plan :
        // on passe par une notification a toucher.
        Notification n = new Notification.Builder(this, CH_ALERTS)
                .setSmallIcon(R.drawable.ic_launcher)
                .setContentTitle(L.t("Afficher l'écran sur le PC ?"))
                .setContentText(L.t("Touchez pour autoriser ") + l.name)
                .setContentIntent(PendingIntent.getActivity(this, 8, act, PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT))
                .setAutoCancel(true)
                .build();
        getSystemService(NotificationManager.class).notify(8, n);
    }

    void screenStatus(String pcId, String state, String msg) {
        sendTo(pcId, Proto.packet("phonelink.screen.status", Proto.obj("state", state, "message", msg == null ? "" : msg)));
    }

    // ============================================================ divers
    void alert(String title, String text, int id) {
        Notification n = new Notification.Builder(this, CH_ALERTS)
                .setSmallIcon(R.drawable.ic_launcher)
                .setContentTitle(title)
                .setContentText(text)
                .setAutoCancel(true)
                .build();
        getSystemService(NotificationManager.class).notify(100 + id, n);
    }

    List<Peer> snapshot() {
        return new ArrayList<>(peers.values());
    }

    int port() {
        return tcpPort;
    }
}
