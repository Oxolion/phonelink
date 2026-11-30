package app.phonelink;

import org.json.JSONObject;

import java.io.BufferedReader;
import java.io.InputStreamReader;
import java.io.OutputStream;
import java.net.InetAddress;
import java.nio.charset.StandardCharsets;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

import javax.net.ssl.SSLSocket;

/** Connexion chiffree avec un PC. L'envoi passe par un thread dedie (jamais sur le thread principal). */
final class Link {
    final String id;
    String name;
    final String fingerprint;
    final InetAddress addr;
    private final SSLSocket sock;
    private final BufferedReader in;
    private final OutputStream out;
    private final ExecutorService writer = Executors.newSingleThreadExecutor();
    volatile boolean closed;

    Link(String id, String name, String fingerprint, SSLSocket sock, BufferedReader in) throws Exception {
        this.id = id;
        this.name = name;
        this.fingerprint = fingerprint;
        this.sock = sock;
        this.addr = sock.getInetAddress();
        this.in = in;
        this.out = sock.getOutputStream();
    }

    void send(final JSONObject p) {
        if (closed) return;
        final byte[] data = (p.toString() + "\n").getBytes(StandardCharsets.UTF_8);
        try {
            writer.execute(() -> {
                try {
                    out.write(data);
                    out.flush();
                } catch (Exception e) {
                    close();
                }
            });
        } catch (Exception ignored) {
        }
    }

    String readLine() throws Exception {
        return in.readLine();
    }

    void close() {
        if (closed) return;
        closed = true;
        try {
            sock.close();
        } catch (Exception ignored) {
        }
        writer.shutdownNow();
    }

    static BufferedReader reader(SSLSocket s) throws Exception {
        return new BufferedReader(new InputStreamReader(s.getInputStream(), StandardCharsets.UTF_8));
    }
}
