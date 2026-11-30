package app.phonelink;

import android.app.Activity;
import android.content.Intent;
import android.media.projection.MediaProjectionManager;
import android.os.Bundle;

/** Ecran invisible qui affiche la demande d'Android "Commencer l'enregistrement / la diffusion". */
public class ProjectionActivity extends Activity {
    private static final int REQ = 42;

    @Override
    protected void onCreate(Bundle b) {
        super.onCreate(b);
        MediaProjectionManager mpm = getSystemService(MediaProjectionManager.class);
        try {
            startActivityForResult(mpm.createScreenCaptureIntent(), REQ);
        } catch (Exception e) {
            finish();
        }
    }

    @Override
    protected void onActivityResult(int requestCode, int resultCode, Intent data) {
        super.onActivityResult(requestCode, resultCode, data);
        ScreenService.Request r = ScreenService.pending;
        if (requestCode == REQ && resultCode == RESULT_OK && data != null && r != null) {
            Intent svc = new Intent(this, ScreenService.class)
                    .putExtra("code", resultCode)
                    .putExtra("data", data);
            startForegroundService(svc);
        } else if (r != null && LinkService.instance != null) {
            LinkService.instance.screenStatus(r.pcId, "denied", "Refusé sur le téléphone");
            ScreenService.pending = null;
        }
        finish();
    }
}
