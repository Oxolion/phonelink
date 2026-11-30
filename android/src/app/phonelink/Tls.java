package app.phonelink;

import android.security.keystore.KeyGenParameterSpec;
import android.security.keystore.KeyProperties;

import java.math.BigInteger;
import java.net.Socket;
import java.security.KeyPairGenerator;
import java.security.KeyStore;
import java.security.MessageDigest;
import java.security.Principal;
import java.security.PrivateKey;
import java.security.cert.Certificate;
import java.security.cert.X509Certificate;
import java.security.spec.ECGenParameterSpec;
import java.util.Calendar;

import javax.net.ssl.KeyManager;
import javax.net.ssl.SSLContext;
import javax.net.ssl.SSLEngine;
import javax.net.ssl.TrustManager;
import javax.net.ssl.X509ExtendedKeyManager;
import javax.net.ssl.X509TrustManager;
import javax.security.auth.x500.X500Principal;

/**
 * TLS avec un certificat auto-signe genere dans le Keystore Android (la cle privee ne quitte jamais le telephone).
 * La confiance repose sur l'empreinte du certificat du PC, memorisee a l'appairage.
 */
final class Tls {
    private static final String ALIAS = "phonelink";
    private static SSLContext ctx;

    private Tls() {}

    static synchronized void ensureKey(String deviceId) throws Exception {
        KeyStore ks = KeyStore.getInstance("AndroidKeyStore");
        ks.load(null);
        if (ks.containsAlias(ALIAS)) {
            Certificate c = ks.getCertificate(ALIAS);
            if (c instanceof X509Certificate
                    && ((X509Certificate) c).getSubjectX500Principal().getName().contains("CN=" + deviceId)) {
                return;
            }
            ks.deleteEntry(ALIAS);
        }
        Calendar start = Calendar.getInstance();
        start.add(Calendar.YEAR, -1);
        Calendar end = Calendar.getInstance();
        end.add(Calendar.YEAR, 30);
        KeyPairGenerator kpg = KeyPairGenerator.getInstance(KeyProperties.KEY_ALGORITHM_EC, "AndroidKeyStore");
        kpg.initialize(new KeyGenParameterSpec.Builder(ALIAS, KeyProperties.PURPOSE_SIGN | KeyProperties.PURPOSE_VERIFY)
                .setAlgorithmParameterSpec(new ECGenParameterSpec("secp256r1"))
                .setDigests(KeyProperties.DIGEST_NONE, KeyProperties.DIGEST_SHA256, KeyProperties.DIGEST_SHA384,
                        KeyProperties.DIGEST_SHA512)
                .setCertificateSubject(new X500Principal("CN=" + deviceId + ", OU=KDE Connect, O=KDE"))
                .setCertificateSerialNumber(BigInteger.valueOf(System.currentTimeMillis()))
                .setCertificateNotBefore(start.getTime())
                .setCertificateNotAfter(end.getTime())
                .build());
        kpg.generateKeyPair();
        ctx = null;
    }

    static synchronized SSLContext context() throws Exception {
        if (ctx != null) return ctx;
        KeyStore ks = KeyStore.getInstance("AndroidKeyStore");
        ks.load(null);
        final PrivateKey key = (PrivateKey) ks.getKey(ALIAS, null);
        Certificate[] chain = ks.getCertificateChain(ALIAS);
        final X509Certificate[] x509 = new X509Certificate[chain.length];
        for (int i = 0; i < chain.length; i++) x509[i] = (X509Certificate) chain[i];

        KeyManager km = new X509ExtendedKeyManager() {
            @Override public String[] getClientAliases(String t, Principal[] i) { return new String[]{ALIAS}; }
            @Override public String chooseClientAlias(String[] t, Principal[] i, Socket s) { return ALIAS; }
            @Override public String[] getServerAliases(String t, Principal[] i) { return new String[]{ALIAS}; }
            @Override public String chooseServerAlias(String t, Principal[] i, Socket s) { return ALIAS; }
            @Override public X509Certificate[] getCertificateChain(String a) { return x509; }
            @Override public PrivateKey getPrivateKey(String a) { return key; }
            @Override public String chooseEngineClientAlias(String[] t, Principal[] i, SSLEngine e) { return ALIAS; }
            @Override public String chooseEngineServerAlias(String t, Principal[] i, SSLEngine e) { return ALIAS; }
        };
        TrustManager tm = new X509TrustManager() {
            @Override public void checkClientTrusted(X509Certificate[] c, String a) {}
            @Override public void checkServerTrusted(X509Certificate[] c, String a) {}
            @Override public X509Certificate[] getAcceptedIssuers() { return new X509Certificate[0]; }
        };
        SSLContext c = SSLContext.getInstance("TLS");
        c.init(new KeyManager[]{km}, new TrustManager[]{tm}, null);
        ctx = c;
        return c;
    }

    static String fingerprint(Certificate c) {
        try {
            byte[] d = MessageDigest.getInstance("SHA-256").digest(c.getEncoded());
            StringBuilder sb = new StringBuilder();
            for (byte b : d) sb.append(String.format("%02x", b));
            return sb.toString();
        } catch (Exception e) {
            return "";
        }
    }
}
