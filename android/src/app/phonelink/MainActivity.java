package app.phonelink;

import android.Manifest;
import android.app.Activity;
import android.app.NotificationManager;
import android.content.ComponentName;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.graphics.Color;
import android.graphics.Typeface;
import android.graphics.drawable.GradientDrawable;
import android.net.Uri;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.os.PowerManager;
import android.provider.Settings;
import android.text.TextUtils;
import android.util.TypedValue;
import android.view.Gravity;
import android.view.View;
import android.view.ViewGroup;
import android.widget.Button;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.TextView;

import java.util.ArrayList;
import java.util.List;

/** Ecran principal : PC connus, appairage et autorisations. Interface construite en code (aucune bibliotheque). */
public class MainActivity extends Activity {
    private static final int BG = Color.rgb(14, 16, 21);
    private static final int CARD = Color.rgb(22, 25, 32);
    private static final int CARD_HI = Color.rgb(32, 36, 46);
    private static final int TEXT = Color.rgb(232, 235, 242);
    private static final int MUTED = Color.rgb(138, 147, 166);
    private static final int ACCENT = Color.rgb(92, 140, 255);
    private static final int GREEN = Color.rgb(52, 199, 123);
    private static final int ORANGE = Color.rgb(245, 166, 35);

    private final Handler handler = new Handler(Looper.getMainLooper());
    private LinearLayout root;
    private final Runnable tick = new Runnable() {
        @Override
        public void run() {
            render();
            handler.postDelayed(this, 1000);
        }
    };

    private static final String[] RUNTIME = {
            Manifest.permission.POST_NOTIFICATIONS,
            Manifest.permission.READ_SMS, Manifest.permission.SEND_SMS, Manifest.permission.RECEIVE_SMS,
            Manifest.permission.READ_PHONE_STATE, Manifest.permission.READ_CALL_LOG, Manifest.permission.CALL_PHONE,
            Manifest.permission.ANSWER_PHONE_CALLS, Manifest.permission.READ_CONTACTS, Manifest.permission.RECORD_AUDIO
    };

    @Override
    protected void onCreate(Bundle b) {
        super.onCreate(b);
        getWindow().setStatusBarColor(BG);
        getWindow().setNavigationBarColor(BG);
        ScrollView sv = new ScrollView(this);
        sv.setBackgroundColor(BG);
        sv.setFitsSystemWindows(true);
        root = new LinearLayout(this);
        root.setOrientation(LinearLayout.VERTICAL);
        root.setPadding(dp(18), dp(20), dp(18), dp(28));
        sv.addView(root);
        setContentView(sv);
        LinkService.start(this);
        handleIntent(getIntent());
    }

    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        handleIntent(intent);
    }

    private void handleIntent(Intent i) {
        if (i != null && i.getBooleanExtra("stopScreen", false)) ScreenService.stopAll();
    }

    @Override
    protected void onResume() {
        super.onResume();
        if (LinkService.instance != null) LinkService.instance.stopRing();
        handler.post(tick);
    }

    @Override
    protected void onPause() {
        super.onPause();
        handler.removeCallbacks(tick);
    }

    @Override
    public void onRequestPermissionsResult(int code, String[] perms, int[] res) {
        if (LinkService.instance != null) LinkService.instance.refreshPermissions();
        render();
    }

    // ------------------------------------------------------------ rendu
    private void render() {
        root.removeAllViews();
        LinkService s = LinkService.instance;
        List<LinkService.Peer> peers = s == null ? new ArrayList<>() : s.snapshot();
        LinkService.Peer active = null;
        for (LinkService.Peer p : peers) if (p.connected && "paired".equals(p.pair)) active = p;

        LinearLayout head = new LinearLayout(this);
        head.setOrientation(LinearLayout.HORIZONTAL);
        head.setGravity(Gravity.BOTTOM);
        head.addView(text("PhoneLink", 30, TEXT, true));
        TextView ver = text(L.t("  version 1.") + Updater.currentVersion(this), 13, MUTED, false);
        ver.setPadding(dp(8), 0, 0, dp(6));
        head.addView(ver);
        root.addView(head);
        TextView sub = text(active != null ? L.t("Connecté à ") + active.name : L.t("En attente de votre PC sur le Wi-Fi..."),
                15, active != null ? GREEN : MUTED, false);
        sub.setPadding(0, dp(2), 0, dp(18));
        root.addView(sub);

        // PC
        LinearLayout pcs = card();
        pcs.addView(section(L.t("Ordinateurs")));
        if (peers.isEmpty()) {
            pcs.addView(text(L.t("Lancez PhoneLink sur le PC, sur le même réseau Wi-Fi. Il apparaîtra ici."), 14, MUTED, false));
        }
        for (LinkService.Peer p : peers) pcs.addView(peerRow(p));
        root.addView(pcs);

        // Autorisations
        LinearLayout perms = card();
        perms.addView(section(L.t("Autorisations")));
        int missing = 0;
        missing += permRow(perms, L.t("Notifications, SMS, appels, contacts et son"),
                L.t("Pour les messages, les appels, les contacts et le son du téléphone sur le PC."),
                allRuntimeGranted(), v -> requestPermissions(RUNTIME, 1)) ? 0 : 1;
        missing += permRow(perms, L.t("Accès aux notifications"),
                L.t("Pour afficher les notifications du téléphone sur le PC et y répondre."),
                notifListenerOn(), v -> open(new Intent(Settings.ACTION_NOTIFICATION_LISTENER_SETTINGS))) ? 0 : 1;
        missing += permRow(perms, L.t("Contrôle depuis le PC"),
                L.t("Accessibilité > Applications installées > PhoneLink. Pour piloter le téléphone à la souris."),
                accessibilityOn(), v -> open(new Intent(Settings.ACTION_ACCESSIBILITY_SETTINGS))) ? 0 : 1;
        missing += permRow(perms, L.t("Ouverture à distance"),
                L.t("Permet au PC de demander l'affichage de l'écran sans passer par une notification."),
                Settings.canDrawOverlays(this),
                v -> open(new Intent(Settings.ACTION_MANAGE_OVERLAY_PERMISSION, Uri.parse("package:" + getPackageName())))) ? 0 : 1;
        missing += permRow(perms, L.t("Fonctionner en arrière-plan"),
                L.t("Évite qu'Android coupe la connexion pour économiser la batterie."),
                batteryOk(),
                v -> open(new Intent(Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS, Uri.parse("package:" + getPackageName())))) ? 0 : 1;
        missing += permRow(perms, L.t("Mises à jour automatiques"),
                L.t("Permet au PC d'installer les nouvelles versions de PhoneLink."),
                getPackageManager().canRequestPackageInstalls(),
                v -> open(new Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, Uri.parse("package:" + getPackageName())))) ? 0 : 1;
        if (!notifListenerOn() || !accessibilityOn()) {
            TextView hint = text(L.t("Si Android indique « Paramètre restreint » : ouvrez les infos de l'application, menu ⋮ en haut à droite, puis « Autoriser les paramètres restreints »."),
                    13, ORANGE, false);
            hint.setPadding(0, dp(10), 0, dp(6));
            perms.addView(hint);
            perms.addView(button(L.t("Infos de l'application"), false,
                    v -> open(new Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.parse("package:" + getPackageName())))));
        }
        root.addView(perms);
        if (missing == 0) {
            TextView ok = text(L.t("Tout est prêt. Vous pouvez fermer cette application, elle reste active en arrière-plan."), 13, MUTED, false);
            ok.setPadding(dp(4), dp(4), dp(4), 0);
            root.addView(ok);
        }
        if (ScreenService.active()) {
            TextView sh = text(ScreenService.isStreaming() ? L.t("L'écran est affiché sur le PC.") : L.t("Partage d'écran prêt : le PC peut afficher l'écran sans redemander."), 13, MUTED, false);
            sh.setPadding(dp(4), dp(12), dp(4), dp(6));
            root.addView(sh);
            root.addView(button(L.t("Couper le partage d'écran"), true, v -> ScreenService.stopAll()));
        }
    }

    private View peerRow(final LinkService.Peer p) {
        LinearLayout row = new LinearLayout(this);
        row.setOrientation(LinearLayout.VERTICAL);
        row.setPadding(0, dp(8), 0, dp(8));
        row.addView(text(p.name == null ? p.id : p.name, 17, TEXT, true));
        String state;
        int col;
        switch (p.pair) {
            case "paired": state = p.connected ? L.t("Connecté") : L.t("Appairé, hors ligne"); col = p.connected ? GREEN : MUTED; break;
            case "requested_by_peer": state = L.t("Demande d'appairage"); col = ORANGE; break;
            case "requested_by_us": state = L.t("Acceptez sur le PC..."); col = ORANGE; break;
            default: state = p.connected ? L.t("Non appairé") : L.t("Hors ligne"); col = MUTED;
        }
        row.addView(text(state + (p.ip != null ? "  ·  " + p.ip : ""), 13, col, false));
        LinearLayout btns = new LinearLayout(this);
        btns.setOrientation(LinearLayout.HORIZONTAL);
        btns.setPadding(0, dp(8), 0, 0);
        final LinkService s = LinkService.instance;
        if (s != null && p.connected) {
            switch (p.pair) {
                case "none":
                    btns.addView(button(L.t("Appairer"), true, v -> s.requestPair(p.id)));
                    break;
                case "requested_by_peer":
                    btns.addView(button(L.t("Accepter"), true, v -> s.acceptPair(p.id)));
                    btns.addView(space());
                    btns.addView(button(L.t("Refuser"), false, v -> s.rejectPair(p.id)));
                    break;
                case "paired":
                    btns.addView(button(L.t("Dissocier"), false, v -> s.unpair(p.id)));
                    break;
            }
        }
        if (btns.getChildCount() > 0) row.addView(btns);
        return row;
    }

    // ------------------------------------------------------------ autorisations
    private boolean allRuntimeGranted() {
        for (String p : RUNTIME) if (checkSelfPermission(p) != PackageManager.PERMISSION_GRANTED) return false;
        return true;
    }

    private boolean notifListenerOn() {
        NotificationManager nm = getSystemService(NotificationManager.class);
        return nm.isNotificationListenerAccessGranted(new ComponentName(this, NotifListener.class));
    }

    private boolean accessibilityOn() {
        String s = Settings.Secure.getString(getContentResolver(), Settings.Secure.ENABLED_ACCESSIBILITY_SERVICES);
        if (s == null) return false;
        String me = new ComponentName(this, InputService.class).flattenToString();
        TextUtils.SimpleStringSplitter sp = new TextUtils.SimpleStringSplitter(':');
        sp.setString(s);
        while (sp.hasNext()) if (sp.next().equalsIgnoreCase(me)) return true;
        return false;
    }

    private boolean batteryOk() {
        PowerManager pm = getSystemService(PowerManager.class);
        return pm.isIgnoringBatteryOptimizations(getPackageName());
    }

    private void open(Intent i) {
        try {
            startActivity(i);
        } catch (Exception e) {
            startActivity(new Intent(Settings.ACTION_SETTINGS));
        }
    }

    // ------------------------------------------------------------ composants
    private boolean permRow(LinearLayout parent, String title, String detail, boolean ok, View.OnClickListener action) {
        LinearLayout row = new LinearLayout(this);
        row.setOrientation(LinearLayout.HORIZONTAL);
        row.setGravity(Gravity.CENTER_VERTICAL);
        row.setPadding(0, dp(8), 0, dp(8));
        TextView dot = text("●", 14, ok ? GREEN : ORANGE, false);
        dot.setPadding(0, 0, dp(12), 0);
        row.addView(dot);
        LinearLayout col = new LinearLayout(this);
        col.setOrientation(LinearLayout.VERTICAL);
        col.addView(text(title, 15, TEXT, true));
        col.addView(text(detail, 12.5f, MUTED, false));
        row.addView(col, new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1));
        if (!ok) row.addView(button(L.t("Activer"), true, action));
        parent.addView(row);
        return ok;
    }

    private LinearLayout card() {
        LinearLayout c = new LinearLayout(this);
        c.setOrientation(LinearLayout.VERTICAL);
        c.setPadding(dp(16), dp(14), dp(16), dp(14));
        GradientDrawable g = new GradientDrawable();
        g.setColor(CARD);
        g.setCornerRadius(dp(18));
        g.setStroke(dp(1), Color.rgb(38, 43, 54));
        c.setBackground(g);
        LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        lp.bottomMargin = dp(14);
        c.setLayoutParams(lp);
        return c;
    }

    private TextView section(String s) {
        TextView t = text(s, 17, TEXT, true);
        t.setPadding(0, 0, 0, dp(4));
        return t;
    }

    private TextView text(String s, float sp, int color, boolean bold) {
        TextView t = new TextView(this);
        t.setText(s);
        t.setTextSize(TypedValue.COMPLEX_UNIT_SP, sp);
        t.setTextColor(color);
        if (bold) t.setTypeface(Typeface.create("sans-serif-medium", Typeface.NORMAL));
        return t;
    }

    private Button button(String label, boolean primary, View.OnClickListener l) {
        Button b = new Button(this);
        b.setText(label);
        b.setAllCaps(false);
        b.setTextSize(TypedValue.COMPLEX_UNIT_SP, 14);
        b.setTextColor(primary ? Color.WHITE : TEXT);
        GradientDrawable g = new GradientDrawable();
        g.setColor(primary ? ACCENT : CARD_HI);
        g.setCornerRadius(dp(12));
        b.setBackground(g);
        b.setPadding(dp(16), 0, dp(16), 0);
        b.setMinHeight(dp(40));
        b.setMinimumHeight(dp(40));
        b.setStateListAnimator(null);
        b.setOnClickListener(l);
        return b;
    }

    private View space() {
        View v = new View(this);
        v.setLayoutParams(new LinearLayout.LayoutParams(dp(10), 1));
        return v;
    }

    private int dp(float v) {
        return Math.round(v * getResources().getDisplayMetrics().density);
    }
}
