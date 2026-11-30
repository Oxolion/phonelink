package app.phonelink;

import android.Manifest;
import android.content.ContentResolver;
import android.content.Context;
import android.content.pm.PackageManager;
import android.database.Cursor;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.net.Uri;
import android.provider.ContactsContract.CommonDataKinds.Phone;
import android.util.Base64;

import org.json.JSONArray;
import org.json.JSONObject;

import java.io.ByteArrayOutputStream;
import java.io.InputStream;
import java.util.HashSet;
import java.util.LinkedHashMap;
import java.util.Map;
import java.util.Set;

/** Carnet d'adresses envoye au PC : nom, numeros, favori et petite photo (JPEG 96 px). */
final class Contacts {
    private Contacts() {}

    /** Envoie le carnet par lots de 40 (les photos rendent un envoi unique trop volumineux). l == null : a tous les PC. */
    static void send(Context c, Link l) {
        if (c.checkSelfPermission(Manifest.permission.READ_CONTACTS) != PackageManager.PERMISSION_GRANTED) {
            log(l, "Contacts : autorisation non accordée sur le téléphone");
            return;
        }
        JSONArray all;
        try {
            all = all(c);
        } catch (Throwable t) {
            log(l, "Contacts : erreur de lecture " + t);
            return;
        }
        int total = all.length();
        if (total == 0) {
            emit(l, Proto.packet("phonelink.contacts", Proto.obj("contacts", new JSONArray(), "offset", 0, "total", 0)));
            return;
        }
        for (int off = 0; off < total; off += 40) {
            JSONArray part = new JSONArray();
            for (int i = off; i < Math.min(total, off + 40); i++) part.put(all.opt(i));
            emit(l, Proto.packet("phonelink.contacts", Proto.obj("contacts", part, "offset", off, "total", total)));
        }
    }

    private static void emit(Link l, JSONObject p) {
        if (l != null) l.send(p);
        else LinkService.broadcast(p);
    }

    static void log(Link l, String msg) {
        emit(l, Proto.packet("phonelink.log", Proto.obj("message", msg)));
    }

    static JSONArray all(Context ctx) {
        JSONArray out = new JSONArray();
        if (ctx.checkSelfPermission(Manifest.permission.READ_CONTACTS) != PackageManager.PERMISSION_GRANTED) return out;
        ContentResolver cr = ctx.getContentResolver();
        Map<Long, JSONObject> byId = new LinkedHashMap<>();
        Map<Long, Set<String>> seen = new LinkedHashMap<>();
        String[] cols = {Phone.CONTACT_ID, Phone.DISPLAY_NAME_PRIMARY, Phone.NUMBER, Phone.TYPE, Phone.LABEL,
                Phone.STARRED, Phone.PHOTO_THUMBNAIL_URI};
        try (Cursor c = cr.query(Phone.CONTENT_URI, cols, null, null, Phone.DISPLAY_NAME_PRIMARY + " COLLATE LOCALIZED ASC")) {
            if (c == null) return out;
            while (c.moveToNext()) {
                long id = c.getLong(0);
                String number = c.getString(2);
                if (number == null || number.trim().isEmpty()) continue;
                JSONObject o = byId.get(id);
                if (o == null) {
                    String name = c.getString(1);
                    o = Proto.obj("id", String.valueOf(id), "name", name == null ? number : name,
                            "starred", c.getInt(5) == 1, "numbers", new JSONArray());
                    String thumb = c.getString(6);
                    if (thumb != null) {
                        String photo = photo(cr, Uri.parse(thumb));
                        if (photo != null) o.put("photo", photo);
                    }
                    byId.put(id, o);
                    seen.put(id, new HashSet<>());
                }
                String key = number.replaceAll("[^0-9+]", "");
                if (!seen.get(id).add(key)) continue;
                CharSequence label = Phone.getTypeLabel(ctx.getResources(), c.getInt(3), c.getString(4));
                o.getJSONArray("numbers").put(Proto.obj("number", number, "type", label == null ? "" : label.toString()));
            }
        } catch (Exception e) {
            log(null, "Contacts : " + e);
        }
        for (JSONObject o : byId.values()) out.put(o);
        return out;
    }

    private static String photo(ContentResolver cr, Uri uri) {
        try (InputStream in = cr.openInputStream(uri)) {
            if (in == null) return null;
            Bitmap b = BitmapFactory.decodeStream(in);
            if (b == null) return null;
            Bitmap s = Bitmap.createScaledBitmap(b, 96, 96, true);
            ByteArrayOutputStream bos = new ByteArrayOutputStream();
            s.compress(Bitmap.CompressFormat.JPEG, 80, bos);
            return Base64.encodeToString(bos.toByteArray(), Base64.NO_WRAP);
        } catch (Exception e) {
            return null;
        }
    }
}
