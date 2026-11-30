package app.phonelink;

import android.content.Context;
import android.content.SharedPreferences;
import android.os.Build;
import android.provider.Settings;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

import java.util.UUID;

/** Format des paquets (compatible avec PhoneLink sur PC) et identite de l'appareil. */
final class Proto {
    static final int PROTOCOL_VERSION = 8;
    static final int UDP_PORT = 1716;
    static final int TCP_MIN = 1716;
    static final int TCP_MAX = 1764;

    static final String[] INCOMING = {
            "kdeconnect.pair", "kdeconnect.ping", "kdeconnect.notification.request", "kdeconnect.notification.reply",
            "kdeconnect.notification.action", "kdeconnect.sms.request", "kdeconnect.sms.request_conversations",
            "kdeconnect.sms.request_conversation", "kdeconnect.telephony.request_mute", "kdeconnect.findmyphone.request",
            "kdeconnect.clipboard", "kdeconnect.clipboard.connect", "phonelink.call", "phonelink.screen.start",
            "phonelink.screen.stop", "phonelink.input", "phonelink.contacts.request", "phonelink.update.available"
    };
    static final String[] OUTGOING = {
            "kdeconnect.ping", "kdeconnect.battery", "kdeconnect.notification", "kdeconnect.sms.messages",
            "kdeconnect.telephony", "phonelink.screen.status", "phonelink.contacts", "phonelink.update.status", "phonelink.log"
    };

    private Proto() {}

    static JSONObject packet(String type, JSONObject body) {
        JSONObject p = new JSONObject();
        try {
            p.put("id", System.currentTimeMillis());
            p.put("type", type);
            p.put("body", body == null ? new JSONObject() : body);
        } catch (JSONException ignored) {
        }
        return p;
    }

    static JSONObject obj(Object... kv) {
        JSONObject o = new JSONObject();
        try {
            for (int i = 0; i + 1 < kv.length; i += 2) o.put((String) kv[i], kv[i + 1]);
        } catch (JSONException ignored) {
        }
        return o;
    }

    static SharedPreferences prefs(Context c) {
        return c.getSharedPreferences("phonelink", Context.MODE_PRIVATE);
    }

    static String deviceId(Context c) {
        SharedPreferences p = prefs(c);
        String id = p.getString("device_id", null);
        if (id == null) {
            id = UUID.randomUUID().toString().replace("-", "");
            p.edit().putString("device_id", id).apply();
        }
        return id;
    }

    static String deviceName(Context c) {
        String n = null;
        try {
            n = Settings.Global.getString(c.getContentResolver(), Settings.Global.DEVICE_NAME);
        } catch (Exception ignored) {
        }
        if (n == null || n.isEmpty()) n = Build.MODEL;
        return n;
    }

    static JSONObject identity(Context c, int tcpPort) {
        JSONObject b = obj(
                "deviceId", deviceId(c),
                "deviceName", deviceName(c),
                "deviceType", "phone",
                "protocolVersion", PROTOCOL_VERSION,
                "tcpPort", tcpPort,
                "phonelink", 1,
                "appVersion", Updater.currentVersion(c));
        try {
            b.put("incomingCapabilities", new JSONArray(INCOMING));
            b.put("outgoingCapabilities", new JSONArray(OUTGOING));
        } catch (JSONException ignored) {
        }
        return packet("kdeconnect.identity", b);
    }

    // ---- appareils de confiance (PC appaires) : id -> {name, fp}
    static JSONObject trusted(Context c) {
        try {
            return new JSONObject(prefs(c).getString("trusted", "{}"));
        } catch (JSONException e) {
            return new JSONObject();
        }
    }

    static boolean isTrusted(Context c, String id, String fp) {
        JSONObject t = trusted(c).optJSONObject(id);
        return t != null && fp.equals(t.optString("fp"));
    }

    static void setTrusted(Context c, String id, String name, String fp) {
        JSONObject t = trusted(c);
        try {
            t.put(id, obj("name", name, "fp", fp));
        } catch (JSONException ignored) {
        }
        prefs(c).edit().putString("trusted", t.toString()).apply();
    }

    static void removeTrusted(Context c, String id) {
        JSONObject t = trusted(c);
        t.remove(id);
        prefs(c).edit().putString("trusted", t.toString()).apply();
    }
}
