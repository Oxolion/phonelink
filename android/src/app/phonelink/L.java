package app.phonelink;

import java.util.HashMap;
import java.util.Locale;
import java.util.Map;

/**
 * Traduction de l'interface du telephone selon la langue de l'appareil.
 * Cle = texte francais (source), valeurs = [en, es, de, it, pt].
 * Toute autre langue retombe sur l'anglais ; le francais utilise la cle telle quelle.
 */
final class L {
    private L() {}

    /** Indice de colonne dans la table, ou -1 pour le francais (la cle elle-meme). */
    private static int col() {
        switch (Locale.getDefault().getLanguage()) {
            case "fr": return -1;
            case "es": return 1;
            case "de": return 2;
            case "it": return 3;
            case "pt": return 4;
            default: return 0; // en et toutes les autres langues
        }
    }

    static String t(String fr) {
        int i = col();
        if (i < 0) return fr;
        String[] row = TABLE.get(fr);
        if (row == null || i >= row.length || row[i] == null) return fr;
        return row[i];
    }

    private static final Map<String, String[]> TABLE = new HashMap<>();

    private static void p(String fr, String en, String es, String de, String it, String pt) {
        TABLE.put(fr, new String[]{en, es, de, it, pt});
    }

    static {
        // En-tete et etat de connexion
        p("  version 1.", "  version 1.", "  versión 1.", "  Version 1.", "  versione 1.", "  versão 1.");
        p("Connecté à ", "Connected to ", "Conectado a ", "Verbunden mit ", "Connesso a ", "Conectado a ");
        p("En attente de votre PC sur le Wi-Fi...", "Waiting for your PC on Wi-Fi...", "Esperando tu PC en la red Wi-Fi...", "Warte auf deinen PC im WLAN...", "In attesa del tuo PC sul Wi-Fi...", "Aguardando seu PC no Wi-Fi...");

        // Carte Ordinateurs
        p("Ordinateurs", "Computers", "Ordenadores", "Computer", "Computer", "Computadores");
        p("Lancez PhoneLink sur le PC, sur le même réseau Wi-Fi. Il apparaîtra ici.", "Start PhoneLink on your PC, on the same Wi-Fi network. It will appear here.", "Inicia PhoneLink en el PC, en la misma red Wi-Fi. Aparecerá aquí.", "Starte PhoneLink auf dem PC im selben WLAN. Er erscheint hier.", "Avvia PhoneLink sul PC, sulla stessa rete Wi-Fi. Apparirà qui.", "Inicie o PhoneLink no PC, na mesma rede Wi-Fi. Ele aparecerá aqui.");

        // Etats d'appairage
        p("Connecté", "Connected", "Conectado", "Verbunden", "Connesso", "Conectado");
        p("Appairé, hors ligne", "Paired, offline", "Emparejado, sin conexión", "Gekoppelt, offline", "Associato, offline", "Emparelhado, offline");
        p("Demande d'appairage", "Pairing request", "Solicitud de emparejamiento", "Kopplungsanfrage", "Richiesta di associazione", "Solicitação de emparelhamento");
        p("Acceptez sur le PC...", "Accept on the PC...", "Acepta en el PC...", "Auf dem PC bestätigen...", "Accetta sul PC...", "Aceite no PC...");
        p("Non appairé", "Not paired", "Sin emparejar", "Nicht gekoppelt", "Non associato", "Não emparelhado");
        p("Hors ligne", "Offline", "Sin conexión", "Offline", "Offline", "Offline");

        // Boutons
        p("Appairer", "Pair", "Emparejar", "Koppeln", "Associa", "Emparelhar");
        p("Accepter", "Accept", "Aceptar", "Annehmen", "Accetta", "Aceitar");
        p("Refuser", "Decline", "Rechazar", "Ablehnen", "Rifiuta", "Recusar");
        p("Dissocier", "Unpair", "Desemparejar", "Entkoppeln", "Dissocia", "Desemparelhar");
        p("Activer", "Enable", "Activar", "Aktivieren", "Attiva", "Ativar");
        p("Infos de l'application", "App info", "Información de la aplicación", "App-Info", "Info dell'app", "Informações do aplicativo");

        // Carte Autorisations
        p("Autorisations", "Permissions", "Permisos", "Berechtigungen", "Autorizzazioni", "Permissões");
        p("Notifications, SMS, appels, contacts et son", "Notifications, SMS, calls, contacts and sound", "Notificaciones, SMS, llamadas, contactos y sonido", "Benachrichtigungen, SMS, Anrufe, Kontakte und Ton", "Notifiche, SMS, chiamate, contatti e audio", "Notificações, SMS, chamadas, contatos e som");
        p("Pour les messages, les appels, les contacts et le son du téléphone sur le PC.", "For messages, calls, contacts and phone sound on the PC.", "Para los mensajes, las llamadas, los contactos y el sonido del teléfono en el PC.", "Für Nachrichten, Anrufe, Kontakte und den Telefonton auf dem PC.", "Per i messaggi, le chiamate, i contatti e l'audio del telefono sul PC.", "Para as mensagens, chamadas, contatos e o som do telefone no PC.");
        p("Accès aux notifications", "Notification access", "Acceso a las notificaciones", "Benachrichtigungszugriff", "Accesso alle notifiche", "Acesso às notificações");
        p("Pour afficher les notifications du téléphone sur le PC et y répondre.", "To show phone notifications on the PC and reply to them.", "Para mostrar las notificaciones del teléfono en el PC y responderlas.", "Um Telefon-Benachrichtigungen auf dem PC anzuzeigen und zu beantworten.", "Per mostrare le notifiche del telefono sul PC e rispondervi.", "Para mostrar as notificações do telefone no PC e respondê-las.");
        p("Contrôle depuis le PC", "Control from the PC", "Control desde el PC", "Steuerung vom PC", "Controllo dal PC", "Controle pelo PC");
        p("Accessibilité > Applications installées > PhoneLink. Pour piloter le téléphone à la souris.", "Accessibility > Installed apps > PhoneLink. To control the phone with the mouse.", "Accesibilidad > Aplicaciones instaladas > PhoneLink. Para controlar el teléfono con el ratón.", "Bedienungshilfen > Installierte Apps > PhoneLink. Um das Telefon mit der Maus zu steuern.", "Accessibilità > App installate > PhoneLink. Per controllare il telefono con il mouse.", "Acessibilidade > Aplicativos instalados > PhoneLink. Para controlar o telefone com o mouse.");
        p("Ouverture à distance", "Remote opening", "Apertura remota", "Aus der Ferne öffnen", "Apertura remota", "Abertura remota");
        p("Permet au PC de demander l'affichage de l'écran sans passer par une notification.", "Lets the PC request the screen without going through a notification.", "Permite al PC solicitar la pantalla sin pasar por una notificación.", "Erlaubt dem PC, den Bildschirm ohne Benachrichtigung anzufordern.", "Consente al PC di richiedere lo schermo senza passare da una notifica.", "Permite ao PC solicitar a tela sem passar por uma notificação.");
        p("Fonctionner en arrière-plan", "Run in the background", "Funcionar en segundo plano", "Im Hintergrund laufen", "Funzionare in background", "Funcionar em segundo plano");
        p("Évite qu'Android coupe la connexion pour économiser la batterie.", "Prevents Android from cutting the connection to save battery.", "Evita que Android corte la conexión para ahorrar batería.", "Verhindert, dass Android die Verbindung zum Energiesparen trennt.", "Evita che Android interrompa la connessione per risparmiare batteria.", "Evita que o Android corte a conexão para economizar bateria.");
        p("Mises à jour automatiques", "Automatic updates", "Actualizaciones automáticas", "Automatische Updates", "Aggiornamenti automatici", "Atualizações automáticas");
        p("Permet au PC d'installer les nouvelles versions de PhoneLink.", "Lets the PC install new versions of PhoneLink.", "Permite al PC instalar las nuevas versiones de PhoneLink.", "Erlaubt dem PC, neue Versionen von PhoneLink zu installieren.", "Consente al PC di installare le nuove versioni di PhoneLink.", "Permite ao PC instalar as novas versões do PhoneLink.");
        p("Si Android indique « Paramètre restreint » : ouvrez les infos de l'application, menu ⋮ en haut à droite, puis « Autoriser les paramètres restreints ».", "If Android shows \"Restricted setting\": open the app info, ⋮ menu at the top right, then \"Allow restricted settings\".", "Si Android indica «Ajuste restringido»: abre la información de la aplicación, menú ⋮ arriba a la derecha, y luego «Permitir ajustes restringidos».", "Wenn Android „Eingeschränkte Einstellung“ anzeigt: Öffne die App-Info, Menü ⋮ oben rechts, dann „Eingeschränkte Einstellungen zulassen“.", "Se Android mostra «Impostazione con restrizioni»: apri le info dell'app, menu ⋮ in alto a destra, poi «Consenti impostazioni con restrizioni».", "Se o Android indicar «Configuração restrita»: abra as informações do aplicativo, menu ⋮ no canto superior direito, e depois «Permitir configurações restritas».");

        // Etat general
        p("Tout est prêt. Vous pouvez fermer cette application, elle reste active en arrière-plan.", "Everything is ready. You can close this app, it stays active in the background.", "Todo está listo. Puedes cerrar esta aplicación, seguirá activa en segundo plano.", "Alles ist bereit. Du kannst diese App schließen, sie bleibt im Hintergrund aktiv.", "Tutto è pronto. Puoi chiudere questa app, resta attiva in background.", "Tudo pronto. Você pode fechar este aplicativo, ele continua ativo em segundo plano.");
        p("L'écran est affiché sur le PC.", "The screen is shown on the PC.", "La pantalla se muestra en el PC.", "Der Bildschirm wird auf dem PC angezeigt.", "Lo schermo è visualizzato sul PC.", "A tela está sendo exibida no PC.");
        p("Partage d'écran prêt : le PC peut afficher l'écran sans redemander.", "Screen sharing ready: the PC can show the screen without asking again.", "Pantalla compartida lista: el PC puede mostrar la pantalla sin volver a preguntar.", "Bildschirmfreigabe bereit: der PC kann den Bildschirm ohne erneute Nachfrage anzeigen.", "Condivisione schermo pronta: il PC può mostrare lo schermo senza chiedere di nuovo.", "Compartilhamento de tela pronto: o PC pode exibir a tela sem perguntar de novo.");
        p("Couper le partage d'écran", "Stop screen sharing", "Detener la pantalla compartida", "Bildschirmfreigabe beenden", "Interrompi condivisione schermo", "Parar compartilhamento de tela");

        // Notification de service (LinkService)
        p("Prêt à se connecter au PC", "Ready to connect to the PC", "Listo para conectarse al PC", "Bereit zur Verbindung mit dem PC", "Pronto a connettersi al PC", "Pronto para conectar ao PC");
        p("Connexion au PC", "PC connection", "Conexión al PC", "PC-Verbindung", "Connessione al PC", "Conexão ao PC");
        p("Demandes du PC", "PC requests", "Solicitudes del PC", "PC-Anfragen", "Richieste dal PC", "Solicitações do PC");
        p("Recherche du PC...", "Searching for the PC...", "Buscando el PC...", "Suche nach dem PC...", "Ricerca del PC...", "Procurando o PC...");

        // Alertes (notifications sur le telephone)
        p("Erreur de sécurité", "Security error", "Error de seguridad", "Sicherheitsfehler", "Errore di sicurezza", "Erro de segurança");
        p("Impossible de créer la clé de chiffrement : ", "Could not create the encryption key: ", "No se pudo crear la clave de cifrado: ", "Verschlüsselungsschlüssel konnte nicht erstellt werden: ", "Impossibile creare la chiave di cifratura: ", "Não foi possível criar a chave de criptografia: ");
        p(" veut se connecter à ce téléphone", " wants to connect to this phone", " quiere conectarse a este teléfono", " möchte sich mit diesem Telefon verbinden", " vuole connettersi a questo telefono", " quer se conectar a este telefone");
        p("Appairage demandé", "Pairing requested", "Emparejamiento solicitado", "Kopplung angefragt", "Associazione richiesta", "Emparelhamento solicitado");
        p("Ping reçu de ", "Ping received from ", "Ping recibido de ", "Ping empfangen von ", "Ping ricevuto da ", "Ping recebido de ");
        p("SMS non envoyé", "SMS not sent", "SMS no enviado", "SMS nicht gesendet", "SMS non inviato", "SMS não enviado");
        p("Autorisation SMS manquante", "Missing SMS permission", "Falta el permiso de SMS", "SMS-Berechtigung fehlt", "Autorizzazione SMS mancante", "Permissão de SMS ausente");
        p("Appel impossible", "Call failed", "Llamada imposible", "Anruf nicht möglich", "Chiamata impossibile", "Chamada impossível");
        p("Autorisez « Téléphone » dans PhoneLink", "Allow \"Phone\" in PhoneLink", "Permite «Teléfono» en PhoneLink", "Erlaube „Telefon“ in PhoneLink", "Autorizza «Telefono» in PhoneLink", "Permita «Telefone» no PhoneLink");
        p("Le PC fait sonner ce téléphone", "The PC is ringing this phone", "El PC está haciendo sonar este teléfono", "Der PC lässt dieses Telefon klingeln", "Il PC sta facendo squillare questo telefono", "O PC está tocando este telefone");
        p("Touchez pour arrêter", "Tap to stop", "Toca para detener", "Zum Stoppen tippen", "Tocca per fermare", "Toque para parar");
        p("Arrêter", "Stop", "Detener", "Stopp", "Ferma", "Parar");
        p("Afficher l'écran sur le PC ?", "Show the screen on the PC?", "¿Mostrar la pantalla en el PC?", "Bildschirm auf dem PC anzeigen?", "Mostrare lo schermo sul PC?", "Exibir a tela no PC?");
        p("Touchez pour autoriser ", "Tap to allow ", "Toca para permitir ", "Zum Erlauben tippen: ", "Tocca per autorizzare ", "Toque para permitir ");

        // Notification de partage d'ecran (ScreenService)
        p("Écran affiché sur le PC", "Screen shown on the PC", "Pantalla mostrada en el PC", "Bildschirm auf dem PC", "Schermo visualizzato sul PC", "Tela exibida no PC");
        p("Partage d'écran prêt", "Screen sharing ready", "Pantalla compartida lista", "Bildschirmfreigabe bereit", "Condivisione schermo pronta", "Compartilhamento de tela pronto");
        p("Touchez pour couper le partage", "Tap to stop sharing", "Toca para detener la pantalla compartida", "Zum Beenden tippen", "Tocca per interrompere la condivisione", "Toque para parar o compartilhamento");
        p("Le PC peut afficher l'écran sans redemander. Touchez pour couper.", "The PC can show the screen without asking again. Tap to stop.", "El PC puede mostrar la pantalla sin volver a preguntar. Toca para detener.", "Der PC kann den Bildschirm ohne erneute Nachfrage anzeigen. Zum Beenden tippen.", "Il PC può mostrare lo schermo senza chiedere di nuovo. Tocca per interrompere.", "O PC pode exibir a tela sem perguntar de novo. Toque para parar.");

        // Notification de mise a jour (Updater)
        p("Mise à jour de PhoneLink disponible", "PhoneLink update available", "Actualización de PhoneLink disponible", "PhoneLink-Update verfügbar", "Aggiornamento di PhoneLink disponibile", "Atualização do PhoneLink disponível");
        p("Touchez pour autoriser les mises à jour automatiques", "Tap to allow automatic updates", "Toca para permitir las actualizaciones automáticas", "Zum Erlauben automatischer Updates tippen", "Tocca per consentire gli aggiornamenti automatici", "Toque para permitir as atualizações automáticas");
    }
}
