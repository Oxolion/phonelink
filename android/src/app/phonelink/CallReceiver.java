package app.phonelink;

import android.Manifest;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.database.Cursor;
import android.net.Uri;
import android.provider.ContactsContract;
import android.telephony.TelephonyManager;

/** Etat des appels : sonnerie, en cours, manque. */
public class CallReceiver extends BroadcastReceiver {
    private static boolean ringing, offhook, ringSent, talkSent;
    private static String number = "";

    @Override
    public void onReceive(Context ctx, Intent intent) {
        if (!TelephonyManager.ACTION_PHONE_STATE_CHANGED.equals(intent.getAction())) return;
        String state = intent.getStringExtra(TelephonyManager.EXTRA_STATE);
        String num = intent.getStringExtra(TelephonyManager.EXTRA_INCOMING_NUMBER);
        boolean canReadNumber = ctx.checkSelfPermission(Manifest.permission.READ_CALL_LOG) == PackageManager.PERMISSION_GRANTED;
        if (num != null && !num.isEmpty()) number = num;

        if (TelephonyManager.EXTRA_STATE_RINGING.equals(state)) {
            ringing = true;
            // Android envoie l'evenement deux fois : sans puis avec le numero.
            if (!ringSent && (num != null || !canReadNumber)) {
                ringSent = true;
                send(ctx, "ringing", false);
            }
        } else if (TelephonyManager.EXTRA_STATE_OFFHOOK.equals(state)) {
            offhook = true;
            if (!talkSent) {
                talkSent = true;
                if (!ringing && LinkService.instance != null) number = LinkService.instance.lastDialed;
                send(ctx, "talking", false);
            }
        } else if (TelephonyManager.EXTRA_STATE_IDLE.equals(state)) {
            if (ringing && !offhook) send(ctx, "missedCall", false);
            send(ctx, offhook ? "talking" : "ringing", true);
            ringing = offhook = ringSent = talkSent = false;
            number = "";
        }
    }

    private static void send(Context ctx, String event, boolean cancel) {
        String contact = lookup(ctx, number);
        LinkService.broadcast(Proto.packet("kdeconnect.telephony", Proto.obj(
                "event", event,
                "phoneNumber", number,
                "contactName", contact,
                "isCancel", cancel)));
    }

    static String lookup(Context ctx, String num) {
        if (num == null || num.isEmpty()) return "";
        if (ctx.checkSelfPermission(Manifest.permission.READ_CONTACTS) != PackageManager.PERMISSION_GRANTED) return "";
        Uri u = Uri.withAppendedPath(ContactsContract.PhoneLookup.CONTENT_FILTER_URI, Uri.encode(num));
        try (Cursor c = ctx.getContentResolver().query(u, new String[]{ContactsContract.PhoneLookup.DISPLAY_NAME}, null, null, null)) {
            if (c != null && c.moveToFirst()) return c.getString(0);
        } catch (Exception ignored) {
        }
        return "";
    }
}
