package app.phonelink;

import android.app.Notification;
import android.app.RemoteInput;
import android.content.Intent;
import android.content.pm.ApplicationInfo;
import android.content.pm.PackageManager;
import android.os.Bundle;
import android.service.notification.NotificationListenerService;
import android.service.notification.StatusBarNotification;

import org.json.JSONArray;
import org.json.JSONObject;

import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;

/** Lit les notifications du telephone, les envoie au PC et execute reponses / actions / suppressions. */
public class NotifListener extends NotificationListenerService {
    static volatile NotifListener inst;
    private final Map<String, Notification.Action> replies = new ConcurrentHashMap<>();
    private final Map<String, Notification.Action[]> actions = new ConcurrentHashMap<>();

    @Override
    public void onListenerConnected() {
        inst = this;
    }

    @Override
    public void onListenerDisconnected() {
        inst = null;
    }

    @Override
    public void onNotificationPosted(StatusBarNotification sbn) {
        LinkService.broadcast(build(sbn, false));
    }

    @Override
    public void onNotificationRemoved(StatusBarNotification sbn) {
        replies.remove(sbn.getKey());
        actions.remove(sbn.getKey());
        LinkService.broadcast(Proto.packet("kdeconnect.notification", Proto.obj("id", sbn.getKey(), "isCancel", true)));
    }

    private JSONObject build(StatusBarNotification sbn, boolean silent) {
        if (sbn.getPackageName().equals(getPackageName())) return null;
        Notification n = sbn.getNotification();
        if (sbn.isOngoing() || (n.flags & Notification.FLAG_GROUP_SUMMARY) != 0) return null;
        Bundle ex = n.extras;
        CharSequence title = ex.getCharSequence(Notification.EXTRA_TITLE);
        CharSequence text = ex.getCharSequence(Notification.EXTRA_BIG_TEXT);
        if (text == null) text = ex.getCharSequence(Notification.EXTRA_TEXT);
        if (title == null && text == null) return null;

        String app = sbn.getPackageName();
        try {
            PackageManager pm = getPackageManager();
            ApplicationInfo ai = pm.getApplicationInfo(app, 0);
            app = pm.getApplicationLabel(ai).toString();
        } catch (Exception ignored) {
        }

        String key = sbn.getKey();
        JSONArray acts = new JSONArray();
        boolean replyable = false;
        if (n.actions != null) {
            for (Notification.Action a : n.actions) {
                RemoteInput[] ri = a.getRemoteInputs();
                if (ri != null && ri.length > 0 && ri[0].getAllowFreeFormInput()) {
                    replies.put(key, a);
                    replyable = true;
                } else if (a.title != null) {
                    acts.put(a.title.toString());
                }
            }
            actions.put(key, n.actions);
        }
        JSONObject b = Proto.obj(
                "id", key,
                "appName", app,
                "title", title == null ? "" : title.toString(),
                "text", text == null ? "" : text.toString(),
                "time", String.valueOf(sbn.getPostTime()),
                "isClearable", sbn.isClearable(),
                "silent", silent,
                "actions", acts);
        if (replyable) {
            try {
                b.put("requestReplyId", key);
            } catch (Exception ignored) {
            }
        }
        return Proto.packet("kdeconnect.notification", b);
    }

    static void sendAll() {
        NotifListener l = inst;
        if (l == null) return;
        try {
            for (StatusBarNotification sbn : l.getActiveNotifications()) {
                LinkService.broadcast(l.build(sbn, true));
            }
        } catch (Exception ignored) {
        }
    }

    static void dismiss(String key) {
        NotifListener l = inst;
        if (l != null) {
            try {
                l.cancelNotification(key);
            } catch (Exception ignored) {
            }
        }
    }

    static void reply(String key, String message) {
        NotifListener l = inst;
        if (l == null) return;
        Notification.Action a = l.replies.get(key);
        if (a == null) return;
        try {
            RemoteInput[] ri = a.getRemoteInputs();
            Intent intent = new Intent();
            Bundle res = new Bundle();
            for (RemoteInput r : ri) res.putCharSequence(r.getResultKey(), message);
            RemoteInput.addResultsToIntent(ri, intent, res);
            a.actionIntent.send(l, 0, intent);
        } catch (Exception ignored) {
        }
    }

    static void action(String key, String title) {
        NotifListener l = inst;
        if (l == null) return;
        Notification.Action[] as = l.actions.get(key);
        if (as == null) return;
        for (Notification.Action a : as) {
            if (a.title != null && a.title.toString().equals(title)) {
                try {
                    a.actionIntent.send();
                } catch (Exception ignored) {
                }
                return;
            }
        }
    }
}
