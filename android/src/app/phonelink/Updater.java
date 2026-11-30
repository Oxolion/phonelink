package app.phonelink;

import android.app.Notification;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageInstaller;
import android.net.Uri;
import android.os.Build;
import android.provider.Settings;

import org.json.JSONObject;

import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.InputStream;
import java.io.OutputStream;
import java.net.HttpURLConnection;
import java.net.URL;
import java.security.MessageDigest;

/**
 * Mise a jour automatique envoyee par le PC : telechargement sur le reseau local, verification de l'empreinte
 * SHA-256 (recue par le canal chiffre) puis installation via PackageInstaller.
 * Une fois que PhoneLink a installe une premiere mise a jour, Android le reconnait comme installeur
 * et les suivantes se font sans confirmation (Android 12+).
 */
final class Updater {
    private static volatile boolean running;

    private Updater() {}

    static long currentVersion(Context c) {
        try {
            return c.getPackageManager().getPackageInfo(c.getPackageName(), 0).getLongVersionCode();
        } catch (Exception e) {
            return 0;
        }
    }

    static void status(String state, String msg) {
        LinkService.broadcast(Proto.packet("phonelink.update.status", Proto.obj("state", state, "message", msg == null ? "" : msg)));
    }

    static void run(LinkService s, JSONObject b) {
        long version = b.optLong("version");
        if (version <= currentVersion(s) || running) return;
        running = true;
        try {
            if (!s.getPackageManager().canRequestPackageInstalls()) {
                status("need_permission", "Autorisez PhoneLink à installer des applications");
                Intent i = new Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, Uri.parse("package:" + s.getPackageName()))
                        .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
                notify(s, L.t("Mise à jour de PhoneLink disponible"), L.t("Touchez pour autoriser les mises à jour automatiques"),
                        PendingIntent.getActivity(s, 21, i, PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT));
                return;
            }
            status("downloading", "");
            File f = new File(s.getCacheDir(), "update.apk");
            MessageDigest md = MessageDigest.getInstance("SHA-256");
            HttpURLConnection c = (HttpURLConnection) new URL(b.getString("url")).openConnection();
            c.setConnectTimeout(8000);
            c.setReadTimeout(20000);
            try (InputStream in = c.getInputStream(); OutputStream out = new FileOutputStream(f)) {
                byte[] buf = new byte[65536];
                int n;
                while ((n = in.read(buf)) > 0) {
                    md.update(buf, 0, n);
                    out.write(buf, 0, n);
                }
            } finally {
                c.disconnect();
            }
            StringBuilder hex = new StringBuilder();
            for (byte x : md.digest()) hex.append(String.format("%02x", x));
            if (!hex.toString().equalsIgnoreCase(b.optString("sha256"))) {
                f.delete();
                status("error", "Fichier reçu altéré, mise à jour annulée");
                return;
            }

            status("installing", "");
            PackageInstaller pi = s.getPackageManager().getPackageInstaller();
            PackageInstaller.SessionParams p = new PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL);
            p.setAppPackageName(s.getPackageName());
            if (Build.VERSION.SDK_INT >= 31) p.setRequireUserAction(PackageInstaller.SessionParams.USER_ACTION_NOT_REQUIRED);
            if (Build.VERSION.SDK_INT >= 34) p.setRequestUpdateOwnership(true);
            int id = pi.createSession(p);
            try (PackageInstaller.Session session = pi.openSession(id)) {
                try (OutputStream out = session.openWrite("base.apk", 0, f.length()); InputStream in = new FileInputStream(f)) {
                    byte[] buf = new byte[65536];
                    int n;
                    while ((n = in.read(buf)) > 0) out.write(buf, 0, n);
                    session.fsync(out);
                }
                Intent done = new Intent(s, UpdateReceiver.class);
                PendingIntent cb = PendingIntent.getBroadcast(s, id, done, PendingIntent.FLAG_MUTABLE | PendingIntent.FLAG_UPDATE_CURRENT);
                session.commit(cb.getIntentSender());
            }
        } catch (Exception e) {
            status("error", e.getMessage() == null ? e.toString() : e.getMessage());
        } finally {
            running = false;
        }
    }

    static void notify(Context c, String title, String text, PendingIntent pi) {
        Notification n = new Notification.Builder(c, LinkService.CH_ALERTS)
                .setSmallIcon(R.drawable.ic_launcher)
                .setContentTitle(title)
                .setContentText(text)
                .setContentIntent(pi)
                .setAutoCancel(true)
                .build();
        c.getSystemService(NotificationManager.class).notify(20, n);
    }
}
