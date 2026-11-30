package app.phonelink;

import android.app.PendingIntent;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageInstaller;
import android.provider.Settings;

/** Resultat de l'installation d'une mise a jour. */
public class UpdateReceiver extends BroadcastReceiver {
    @Override
    public void onReceive(Context ctx, Intent intent) {
        int st = intent.getIntExtra(PackageInstaller.EXTRA_STATUS, -999);
        if (st == PackageInstaller.STATUS_PENDING_USER_ACTION) {
            // Premiere mise a jour (ou Android l'exige) : une confirmation est necessaire.
            Intent confirm = intent.getParcelableExtra(Intent.EXTRA_INTENT);
            if (confirm == null) return;
            confirm.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
            Updater.status("need_confirm", "Confirmez la mise à jour sur le téléphone");
            if (Settings.canDrawOverlays(ctx)) {
                try {
                    ctx.startActivity(confirm);
                    return;
                } catch (Exception ignored) {
                }
            }
            Updater.notify(ctx, "Mise à jour de PhoneLink prête", "Touchez pour installer",
                    PendingIntent.getActivity(ctx, 22, confirm, PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT));
        } else if (st != PackageInstaller.STATUS_SUCCESS) {
            String msg = intent.getStringExtra(PackageInstaller.EXTRA_STATUS_MESSAGE);
            Updater.status("error", msg == null ? "Installation refusée" : msg);
        }
    }
}
