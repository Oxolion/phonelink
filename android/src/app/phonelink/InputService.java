package app.phonelink;

import android.accessibilityservice.AccessibilityService;
import android.accessibilityservice.GestureDescription;
import android.graphics.Path;
import android.hardware.display.DisplayManager;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.util.DisplayMetrics;
import android.view.Display;
import android.view.accessibility.AccessibilityEvent;
import android.view.accessibility.AccessibilityNodeInfo;

import org.json.JSONObject;

/** Execute les gestes envoyes par le PC (clic, glissement, retour, accueil, saisie de texte). */
public class InputService extends AccessibilityService {
    static volatile InputService inst;
    private static final Handler main = new Handler(Looper.getMainLooper());

    @Override
    protected void onServiceConnected() {
        inst = this;
    }

    @Override
    public boolean onUnbind(android.content.Intent intent) {
        inst = null;
        return super.onUnbind(intent);
    }

    @Override
    public void onAccessibilityEvent(AccessibilityEvent event) {}

    @Override
    public void onInterrupt() {}

    static boolean enabled() {
        return inst != null;
    }

    static void handle(final JSONObject b) {
        final InputService s = inst;
        if (s == null) return;
        main.post(() -> s.run(b));
    }

    private float[] size() {
        DisplayMetrics m = new DisplayMetrics();
        Display d = getSystemService(DisplayManager.class).getDisplay(Display.DEFAULT_DISPLAY);
        d.getRealMetrics(m);
        return new float[]{m.widthPixels, m.heightPixels};
    }

    private void gesture(float x1, float y1, float x2, float y2, long duration) {
        float[] sz = size();
        Path p = new Path();
        p.moveTo(clamp(x1) * (sz[0] - 1), clamp(y1) * (sz[1] - 1));
        if (x1 != x2 || y1 != y2) p.lineTo(clamp(x2) * (sz[0] - 1), clamp(y2) * (sz[1] - 1));
        GestureDescription g = new GestureDescription.Builder()
                .addStroke(new GestureDescription.StrokeDescription(p, 0, Math.max(1, duration)))
                .build();
        dispatchGesture(g, null, null);
    }

    private static float clamp(double v) {
        return (float) Math.max(0, Math.min(1, v));
    }

    private void run(JSONObject b) {
        switch (b.optString("action")) {
            case "tap": {
                float x = (float) b.optDouble("x"), y = (float) b.optDouble("y");
                gesture(x, y, x, y, b.optLong("duration", 40));
                break;
            }
            case "swipe":
                gesture((float) b.optDouble("x1"), (float) b.optDouble("y1"),
                        (float) b.optDouble("x2"), (float) b.optDouble("y2"), b.optLong("duration", 300));
                break;
            case "key":
                switch (b.optString("key")) {
                    case "back": performGlobalAction(GLOBAL_ACTION_BACK); break;
                    case "home": performGlobalAction(GLOBAL_ACTION_HOME); break;
                    case "recents": performGlobalAction(GLOBAL_ACTION_RECENTS); break;
                    case "notifications": performGlobalAction(GLOBAL_ACTION_NOTIFICATIONS); break;
                    case "lock": performGlobalAction(GLOBAL_ACTION_LOCK_SCREEN); break;
                    case "backspace": editText(null, true); break;
                    case "enter": {
                        AccessibilityNodeInfo n = findFocus(AccessibilityNodeInfo.FOCUS_INPUT);
                        if (n != null) n.performAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_IME_ENTER.getId());
                        break;
                    }
                }
                break;
            case "text":
                editText(b.optString("text"), false);
                break;
        }
    }

    private void editText(String add, boolean backspace) {
        AccessibilityNodeInfo n = findFocus(AccessibilityNodeInfo.FOCUS_INPUT);
        if (n == null || !n.isEditable()) return;
        CharSequence cur = n.getText();
        String s = (cur == null || n.isShowingHintText()) ? "" : cur.toString();
        if (backspace) {
            if (s.isEmpty()) return;
            s = s.substring(0, s.offsetByCodePoints(s.length(), -1));
        } else {
            s = s + add;
        }
        Bundle args = new Bundle();
        args.putCharSequence(AccessibilityNodeInfo.ACTION_ARGUMENT_SET_TEXT_CHARSEQUENCE, s);
        n.performAction(AccessibilityNodeInfo.ACTION_SET_TEXT, args);
    }
}
