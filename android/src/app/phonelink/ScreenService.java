package app.phonelink;

import android.app.Notification;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.app.Service;
import android.content.Intent;
import android.content.pm.ServiceInfo;
import android.hardware.display.DisplayManager;
import android.hardware.display.VirtualDisplay;
import android.media.MediaCodec;
import android.media.MediaCodecInfo;
import android.media.MediaFormat;
import android.media.projection.MediaProjection;
import android.media.projection.MediaProjectionManager;
import android.os.Handler;
import android.os.IBinder;
import android.os.Looper;
import android.util.DisplayMetrics;
import android.view.Display;
import android.view.Surface;

import java.io.BufferedOutputStream;
import java.io.DataOutputStream;
import java.net.InetSocketAddress;
import java.net.Socket;
import java.nio.ByteBuffer;

import javax.net.ssl.SSLSocket;

/**
 * Diffusion de l'ecran vers le PC : capture (MediaProjection) -> encodeur materiel H.264 -> TLS.
 *
 * L'autorisation de capture n'est demandee qu'une fois : entre deux affichages, la capture reste ouverte
 * mais en pause (aucune image produite ni envoyee). Le PC peut alors relancer l'affichage directement.
 * Elle se ferme si l'utilisateur la coupe, si Android l'arrete, ou au redemarrage du telephone.
 *
 * Trame envoyee : [u8 type][u32 taille][u64 pts us][donnees]
 * type 0 = configuration (SPS/PPS), 1 = image, 2 = taille (u32 largeur, u32 hauteur),
 * type 3 = son (PCM 16 bits signe, 48 kHz, stereo) capte sur le son media du telephone.
 */
public class ScreenService extends Service {
    static final class Request {
        String pcId, host, expectedFp;
        int port, maxSize, bitrate, fps;
        boolean audio;
    }

    static volatile Request pending;
    static volatile ScreenService inst;

    private final Handler main = new Handler(Looper.getMainLooper());
    private MediaProjection projection;
    private VirtualDisplay display;
    private volatile int session;
    private volatile Request current;
    private volatile SSLSocket sock;
    private volatile boolean streaming;

    /** Coupe completement le partage (bouton de l'application ou de la notification). */
    static void stopAll() {
        ScreenService s = inst;
        if (s != null) s.shutdown();
    }

    /** Le PC arrete d'afficher : la capture reste prete pour la prochaine fois. */
    static void pause() {
        ScreenService s = inst;
        if (s != null) s.endSession();
    }

    static void stopIfFor(String pcId) {
        ScreenService s = inst;
        Request r = s == null ? null : s.current;
        if (r != null && pcId.equals(r.pcId)) s.endSession();
    }

    /** Relance l'affichage sans redemander l'autorisation si la capture est encore ouverte. */
    static boolean tryStartDirect(Request r) {
        ScreenService s = inst;
        if (s == null || s.projection == null) return false;
        s.main.post(() -> s.startSession(r));
        return true;
    }

    static boolean active() {
        ScreenService s = inst;
        return s != null && s.projection != null;
    }

    static boolean isStreaming() {
        ScreenService s = inst;
        return s != null && s.streaming;
    }

    @Override
    public IBinder onBind(Intent i) {
        return null;
    }

    private Notification buildNotification() {
        boolean live = streaming;
        return new Notification.Builder(this, LinkService.CH_SERVICE)
                .setSmallIcon(R.drawable.ic_launcher)
                .setContentTitle(live ? L.t("Écran affiché sur le PC") : L.t("Partage d'écran prêt"))
                .setContentText(live ? L.t("Touchez pour couper le partage")
                        : L.t("Le PC peut afficher l'écran sans redemander. Touchez pour couper."))
                .setContentIntent(PendingIntent.getActivity(this, 9, new Intent(this, MainActivity.class).putExtra("stopScreen", true),
                        PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT))
                .setOngoing(true)
                .build();
    }

    private void refreshNotification() {
        NotificationManager nm = getSystemService(NotificationManager.class);
        if (nm != null && inst == this) nm.notify(2, buildNotification());
    }

    @Override
    public int onStartCommand(Intent intent, int flags, int startId) {
        inst = this;
        startForeground(2, buildNotification(), ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PROJECTION);
        Request req = pending;
        pending = null;
        if (projection == null) {
            if (intent == null || req == null) {
                shutdown();
                return START_NOT_STICKY;
            }
            int code = intent.getIntExtra("code", 0);
            Intent data = intent.getParcelableExtra("data");
            try {
                projection = getSystemService(MediaProjectionManager.class).getMediaProjection(code, data);
            } catch (Exception e) {
                projection = null;
            }
            if (projection == null) {
                status(req, "error", "Capture refusée par Android");
                shutdown();
                return START_NOT_STICKY;
            }
            projection.registerCallback(new MediaProjection.Callback() {
                @Override
                public void onStop() {
                    main.post(ScreenService.this::shutdown);
                }
            }, main);
        }
        if (req != null) startSession(req);
        return START_NOT_STICKY;
    }

    private void status(Request r, String state, String msg) {
        LinkService ls = LinkService.instance;
        if (ls != null && r != null) ls.screenStatus(r.pcId, state, msg);
    }

    private void startSession(Request r) {
        endSession();
        final int sid = ++session;
        current = r;
        new Thread(() -> stream(r, sid), "screen").start();
    }

    private void endSession() {
        pauseDisplay();
        session++;
        SSLSocket s = sock;
        if (s != null) {
            try { s.close(); } catch (Exception ignored) {}
        }
    }

    private void stream(Request req, int sid) {
        MediaCodec c = null;
        Surface surface = null;
        try {
            Socket raw = new Socket();
            raw.connect(new InetSocketAddress(req.host, req.port), 8000);
            SSLSocket ssl = (SSLSocket) Tls.context().getSocketFactory().createSocket(raw, req.host, req.port, true);
            ssl.setUseClientMode(true);
            ssl.startHandshake();
            sock = ssl;
            String fp = Tls.fingerprint(ssl.getSession().getPeerCertificates()[0]);
            if (!fp.equals(req.expectedFp)) throw new Exception("certificat du PC inattendu");
            final DataOutputStream out = new DataOutputStream(new BufferedOutputStream(ssl.getOutputStream(), 1 << 16));
            streaming = true;
            main.post(this::refreshNotification);
            status(req, "streaming", "");

            if (req.audio) startAudioCapture(out, sid);

            Display d = getSystemService(DisplayManager.class).getDisplay(Display.DEFAULT_DISPLAY);
            MediaCodec.BufferInfo info = new MediaCodec.BufferInfo();
            while (sid == session) {
                DisplayMetrics m = new DisplayMetrics();
                d.getRealMetrics(m);
                int rotation = d.getRotation();
                float scale = Math.min(1f, req.maxSize > 0 ? (float) req.maxSize / Math.max(m.widthPixels, m.heightPixels) : 1f);
                int w = Math.max(16, Math.round(m.widthPixels * scale) & ~15);
                int h = Math.max(16, Math.round(m.heightPixels * scale) & ~15);

                MediaFormat f = MediaFormat.createVideoFormat(MediaFormat.MIMETYPE_VIDEO_AVC, w, h);
                f.setInteger(MediaFormat.KEY_COLOR_FORMAT, MediaCodecInfo.CodecCapabilities.COLOR_FormatSurface);
                f.setInteger(MediaFormat.KEY_BIT_RATE, req.bitrate);
                f.setInteger(MediaFormat.KEY_FRAME_RATE, req.fps);
                f.setInteger(MediaFormat.KEY_I_FRAME_INTERVAL, 2);
                f.setLong(MediaFormat.KEY_REPEAT_PREVIOUS_FRAME_AFTER, 100_000);
                f.setInteger(MediaFormat.KEY_PROFILE, MediaCodecInfo.CodecProfileLevel.AVCProfileBaseline);
                f.setInteger(MediaFormat.KEY_LEVEL, MediaCodecInfo.CodecProfileLevel.AVCLevel41);
                c = MediaCodec.createEncoderByType(MediaFormat.MIMETYPE_VIDEO_AVC);
                c.configure(f, null, null, MediaCodec.CONFIGURE_FLAG_ENCODE);
                surface = c.createInputSurface();
                c.start();
                synchronized (this) {
                    if (projection == null) break;
                    if (display == null) {
                        display = projection.createVirtualDisplay("PhoneLink", w, h, m.densityDpi,
                                DisplayManager.VIRTUAL_DISPLAY_FLAG_AUTO_MIRROR, surface, null, null);
                    } else {
                        display.resize(w, h, m.densityDpi);
                        display.setSurface(surface);
                    }
                }
                synchronized (out) {
                    out.writeByte(2);
                    out.writeInt(8);
                    out.writeLong(0);
                    out.writeInt(w);
                    out.writeInt(h);
                    out.flush();
                }

                long lastCheck = System.currentTimeMillis();
                while (sid == session) {
                    int idx = c.dequeueOutputBuffer(info, 100_000);
                    if (idx >= 0) {
                        ByteBuffer buf = c.getOutputBuffer(idx);
                        if (buf != null && info.size > 0) {
                            byte[] data = new byte[info.size];
                            buf.position(info.offset);
                            buf.get(data, 0, info.size);
                            boolean config = (info.flags & MediaCodec.BUFFER_FLAG_CODEC_CONFIG) != 0;
                            synchronized (out) {
                                out.writeByte(config ? 0 : 1);
                                out.writeInt(data.length);
                                out.writeLong(info.presentationTimeUs);
                                out.write(data);
                                out.flush();
                            }
                        }
                        c.releaseOutputBuffer(idx, false);
                    }
                    long now = System.currentTimeMillis();
                    if (now - lastCheck > 500) {
                        lastCheck = now;
                        if (d.getRotation() != rotation) break; // rotation : nouvel encodeur a la nouvelle taille
                    }
                }
                if (sid == session) pauseDisplay();
                release(c, surface);
                c = null;
                surface = null;
            }
        } catch (Exception e) {
            if (sid == session) status(req, "error", e.getMessage() == null ? "Connexion interrompue" : e.getMessage());
        }
        if (sid == session) pauseDisplay();
        release(c, surface);
        if (sid == session || current == req) {
            streaming = false;
            status(req, "stopped", "");
            main.post(this::refreshNotification);
        }
    }

    /**
     * Capte le son media du telephone (pas les appels : Android l'interdit) et l'envoie au PC.
     * Necessite l'autorisation micro ; en cas de refus, le partage continue sans son.
     */
    private void startAudioCapture(final java.io.DataOutputStream out, final int sid) {
        if (checkSelfPermission(android.Manifest.permission.RECORD_AUDIO) != android.content.pm.PackageManager.PERMISSION_GRANTED) {
            return;
        }
        final MediaProjection proj = projection;
        if (proj == null) return;
        new Thread(() -> {
            android.media.AudioRecord rec = null;
            try {
                android.media.AudioPlaybackCaptureConfiguration cfg =
                        new android.media.AudioPlaybackCaptureConfiguration.Builder(proj)
                                .addMatchingUsage(android.media.AudioAttributes.USAGE_MEDIA)
                                .addMatchingUsage(android.media.AudioAttributes.USAGE_GAME)
                                .addMatchingUsage(android.media.AudioAttributes.USAGE_UNKNOWN)
                                .build();
                android.media.AudioFormat fmt = new android.media.AudioFormat.Builder()
                        .setEncoding(android.media.AudioFormat.ENCODING_PCM_16BIT)
                        .setSampleRate(48000)
                        .setChannelMask(android.media.AudioFormat.CHANNEL_IN_STEREO)
                        .build();
                int min = android.media.AudioRecord.getMinBufferSize(48000,
                        android.media.AudioFormat.CHANNEL_IN_STEREO, android.media.AudioFormat.ENCODING_PCM_16BIT);
                rec = new android.media.AudioRecord.Builder()
                        .setAudioFormat(fmt)
                        .setBufferSizeInBytes(Math.max(min, 7680) * 2)
                        .setAudioPlaybackCaptureConfig(cfg)
                        .build();
                rec.startRecording();
                byte[] buf = new byte[3840]; // 20 ms de stereo 48 kHz
                while (sid == session) {
                    int n = rec.read(buf, 0, buf.length);
                    if (n <= 0) continue;
                    synchronized (out) {
                        out.writeByte(3);
                        out.writeInt(n);
                        out.writeLong(0);
                        out.write(buf, 0, n);
                        out.flush();
                    }
                }
            } catch (Exception ignored) {
            } finally {
                if (rec != null) {
                    try { rec.stop(); } catch (Exception ignored) {}
                    try { rec.release(); } catch (Exception ignored) {}
                }
            }
        }, "screen-audio").start();
    }

    /** Plus aucune image n'est produite, mais la capture reste ouverte. */
    private synchronized void pauseDisplay() {
        if (display != null) {
            try { display.setSurface(null); } catch (Exception ignored) {}
        }
    }

    private static void release(MediaCodec c, Surface s) {
        if (c != null) {
            try { c.stop(); } catch (Exception ignored) {}
            try { c.release(); } catch (Exception ignored) {}
        }
        if (s != null) s.release();
    }

    synchronized void shutdown() {
        endSession();
        streaming = false;
        if (display != null) {
            try { display.release(); } catch (Exception ignored) {}
            display = null;
        }
        if (projection != null) {
            MediaProjection p = projection;
            projection = null;
            try { p.stop(); } catch (Exception ignored) {}
        }
        if (inst == this) inst = null;
        stopForeground(STOP_FOREGROUND_REMOVE);
        stopSelf();
    }

    @Override
    public void onDestroy() {
        if (inst == this) inst = null;
        super.onDestroy();
    }
}
