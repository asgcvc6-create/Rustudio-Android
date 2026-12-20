package com.logosforgestudios.rustudio;

import android.app.Activity;
import android.app.AlertDialog;
import android.content.ClipData;
import android.content.ClipDescription;
import android.content.ClipboardManager;
import android.content.Context;
import android.content.Intent;
import android.graphics.Color;
import android.os.Bundle;
import android.os.PersistableBundle;
import android.view.Gravity;
import android.view.View;
import android.view.ViewGroup;
import android.webkit.CookieManager;
import android.webkit.WebSettings;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import android.widget.Button;
import android.widget.LinearLayout;
import android.widget.TextView;

/**
 * Sign in to Rokori in a built-in browser and copy the session cookie to the
 * clipboard, to paste into RuStudio's "Add account" field. Needed because
 * the session cookie is HttpOnly: a phone browser cannot show it, but
 * WebView's CookieManager can read it. The cookie value is never displayed
 * or logged; only names and lengths are shown.
 */
public class LoginHelperActivity extends Activity {
    private static final String LOGIN_URL = "https://www.rokori.com/welcome?mode=login";
    private WebView web;

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);

        LinearLayout root = new LinearLayout(this);
        root.setOrientation(LinearLayout.VERTICAL);
        root.setBackgroundColor(Color.parseColor("#111114"));
        root.setFitsSystemWindows(true);

        TextView help = new TextView(this);
        help.setText("1) سجّل الدخول إلى Rokori في الصفحة أدناه.\n"
                + "2) بعد ظهور حسابك اضغط «نسخ الجلسة».\n"
                + "3) افتح RuStudio ← الحساب ← Add account والصق.");
        help.setTextColor(Color.WHITE);
        help.setTextSize(14);
        help.setPadding(24, 16, 24, 8);
        root.addView(help);

        LinearLayout bar = new LinearLayout(this);
        bar.setOrientation(LinearLayout.HORIZONTAL);
        bar.setGravity(Gravity.CENTER);
        Button copy = new Button(this);
        copy.setText("نسخ الجلسة");
        copy.setOnClickListener(new View.OnClickListener() {
            @Override
            public void onClick(View v) {
                copySession();
            }
        });
        Button open = new Button(this);
        open.setText("فتح RuStudio");
        open.setOnClickListener(new View.OnClickListener() {
            @Override
            public void onClick(View v) {
                Intent i = new Intent();
                i.setClassName(getPackageName(), "com.logosforgestudios.rustudio.RustudioActivity");
                i.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
                startActivity(i);
            }
        });
        bar.addView(copy, new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f));
        bar.addView(open, new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f));
        root.addView(bar);

        web = new WebView(this);
        WebSettings s = web.getSettings();
        s.setJavaScriptEnabled(true);
        s.setDomStorageEnabled(true);
        s.setUserAgentString(s.getUserAgentString().replace("; wv", ""));
        CookieManager cm = CookieManager.getInstance();
        cm.setAcceptCookie(true);
        cm.setAcceptThirdPartyCookies(web, true);
        web.setWebViewClient(new WebViewClient());
        root.addView(web, new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f));

        setContentView(root);
        web.loadUrl(LOGIN_URL);
    }

    private void copySession() {
        CookieManager cm = CookieManager.getInstance();
        cm.flush();
        StringBuilder all = new StringBuilder();
        for (String u : new String[] {"https://www.rokori.com", "https://rokori.com"}) {
            String c = cm.getCookie(u);
            if (c != null && !c.isEmpty()) {
                if (all.length() > 0) all.append("; ");
                all.append(c);
            }
        }
        String bestName = null;
        String bestValue = "";
        StringBuilder names = new StringBuilder();
        for (String part : all.toString().split(";")) {
            int eq = part.indexOf('=');
            if (eq <= 0) continue;
            String name = part.substring(0, eq).trim();
            String value = part.substring(eq + 1).trim();
            names.append("• ").append(name).append("  (").append(value.length()).append(")\n");
            if (name.equals(".ROBLOSECURITY")) {
                bestName = name;
                bestValue = value;
                break;
            }
            // Rokori may keep its session in a short cookie (RBXSID); skip the
            // analytics ones and take the longest of what is left.
            boolean tracker = name.startsWith("RBXEventTracker") || name.startsWith("_ga")
                    || name.startsWith("__cf") || name.startsWith("cf_");
            boolean current = bestName != null && bestName.equals(".ROBLOSECURITY");
            if (!tracker && !current && (bestName == null || name.equals("RBXSID")
                    || (!bestName.equals("RBXSID") && value.length() > bestValue.length()))) {
                bestName = name;
                bestValue = value;
            }
        }
        if (bestName == null || bestValue.length() < 20) {
            new AlertDialog.Builder(this)
                    .setTitle("لم أجد جلسة")
                    .setMessage("تأكد أنك سجّلت الدخول وظهر حسابك، ثم اضغط مرة أخرى.\n\n"
                            + "الكوكيز الموجودة (الاسم وطول القيمة):\n" + names)
                    .setPositiveButton("حسناً", null)
                    .show();
            return;
        }
        String text = bestName.equals(".ROBLOSECURITY") ? bestValue : bestName + "=" + bestValue;
        ClipboardManager cb = (ClipboardManager) getSystemService(Context.CLIPBOARD_SERVICE);
        ClipData clip = ClipData.newPlainText("session", text);
        PersistableBundle extras = new PersistableBundle();
        extras.putBoolean("android.content.extra.IS_SENSITIVE", true);
        clip.getDescription().setExtras(extras);
        cb.setPrimaryClip(clip);
        new AlertDialog.Builder(this)
                .setTitle("تم النسخ")
                .setMessage("نُسخت الجلسة إلى الحافظة.\nاسم الكوكي: " + bestName
                        + "\nطول القيمة: " + bestValue.length()
                        + "\n\nافتح RuStudio ← الحساب ← Add account والصق.\n"
                        + "لا ترسل المنسوخ لأحد.\n\nكل الكوكيز:\n" + names)
                .setPositiveButton("حسناً", null)
                .show();
    }

    @Override
    public void onBackPressed() {
        if (web != null && web.canGoBack()) {
            web.goBack();
        } else {
            super.onBackPressed();
        }
    }
}
