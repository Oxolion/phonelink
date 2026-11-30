package app.phonelink;

import android.content.Context;
import android.database.Cursor;
import android.net.Uri;
import android.telephony.SmsManager;

import org.json.JSONArray;
import org.json.JSONObject;

import java.util.ArrayList;
import java.util.HashSet;
import java.util.Set;

/** Lecture et envoi des SMS (format "kdeconnect.sms.messages" attendu par le PC). */
final class Sms {
    private static final Uri URI = Uri.parse("content://sms");
    private static final String[] COLS = {"_id", "thread_id", "address", "body", "date", "type", "read"};

    private Sms() {}

    private static JSONObject msg(Cursor c) {
        String address = c.getString(2) == null ? "" : c.getString(2);
        JSONArray addrs = new JSONArray();
        addrs.put(Proto.obj("address", address));
        return Proto.obj(
                "_id", c.getLong(0),
                "thread_id", c.getLong(1),
                "address", address,
                "addresses", addrs,
                "body", c.getString(3) == null ? "" : c.getString(3),
                "date", c.getLong(4),
                "type", c.getInt(5),
                "read", c.getInt(6),
                "event", 1);
    }

    static JSONObject packet(JSONArray messages) {
        return Proto.packet("kdeconnect.sms.messages", Proto.obj("messages", messages, "version", 2));
    }

    /** Dernier message de chaque conversation. */
    static JSONArray conversations(Context ctx, int maxThreads) {
        JSONArray out = new JSONArray();
        Set<Long> seen = new HashSet<>();
        try (Cursor c = ctx.getContentResolver().query(URI, COLS, null, null, "date DESC")) {
            if (c == null) return out;
            int scanned = 0;
            while (c.moveToNext() && seen.size() < maxThreads && scanned++ < 5000) {
                long t = c.getLong(1);
                if (seen.add(t)) out.put(msg(c));
            }
        } catch (Exception ignored) {
        }
        return out;
    }

    static JSONArray thread(Context ctx, long threadId, int max) {
        JSONArray out = new JSONArray();
        try (Cursor c = ctx.getContentResolver().query(URI, COLS, "thread_id=?",
                new String[]{String.valueOf(threadId)}, "date DESC")) {
            if (c == null) return out;
            int n = 0;
            while (c.moveToNext() && n++ < max) out.put(msg(c));
        } catch (Exception ignored) {
        }
        return out;
    }

    static long latestId(Context ctx) {
        try (Cursor c = ctx.getContentResolver().query(URI, new String[]{"_id"}, null, null, "_id DESC")) {
            if (c != null && c.moveToFirst()) return c.getLong(0);
        } catch (Exception ignored) {
        }
        return -1;
    }

    static JSONArray since(Context ctx, long lastId) {
        JSONArray out = new JSONArray();
        try (Cursor c = ctx.getContentResolver().query(URI, COLS, "_id>?",
                new String[]{String.valueOf(lastId)}, "_id ASC")) {
            if (c == null) return out;
            while (c.moveToNext()) out.put(msg(c));
        } catch (Exception ignored) {
        }
        return out;
    }

    static void send(Context ctx, String number, String text) {
        SmsManager sm = ctx.getSystemService(SmsManager.class);
        if (sm == null) sm = SmsManager.getDefault();
        ArrayList<String> parts = sm.divideMessage(text);
        sm.sendMultipartTextMessage(number, null, parts, null, null);
    }
}
