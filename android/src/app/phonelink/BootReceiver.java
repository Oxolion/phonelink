package app.phonelink;

import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;

/** Relance la connexion au PC apres un redemarrage ou une mise a jour de l'application. */
public class BootReceiver extends BroadcastReceiver {
    @Override
    public void onReceive(Context ctx, Intent intent) {
        try {
            LinkService.start(ctx);
        } catch (Exception ignored) {
        }
    }
}
