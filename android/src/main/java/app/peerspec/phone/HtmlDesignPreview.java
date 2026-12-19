package app.peerspec.phone;

import android.app.Activity;
import android.app.Dialog;
import android.view.MenuItem;
import android.view.ViewGroup;
import android.view.Window;
import android.webkit.RenderProcessGoneDetail;
import android.webkit.WebResourceRequest;
import android.webkit.WebResourceResponse;
import android.webkit.WebSettings;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import android.widget.LinearLayout;
import android.widget.Toolbar;
import java.io.ByteArrayInputStream;
import java.nio.charset.StandardCharsets;
import java.util.Collections;
import java.util.HashMap;
import java.util.Map;

/** A sandboxed system WebView. Its only resource is the in-memory document supplied by the reader. */
final class HtmlDesignPreview {
    static final String DOCUMENT = "https://preview.invalid/design";
    private static final String POLICY = "sandbox; default-src 'none'; style-src 'unsafe-inline'; "
            + "base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

    static Dialog open(Activity activity, String title, String html) {
        WebView view = new WebView(activity);
        WebSettings settings = view.getSettings();
        settings.setJavaScriptEnabled(false);
        settings.setAllowFileAccess(false);
        settings.setAllowContentAccess(false);
        settings.setBlockNetworkLoads(true);
        settings.setBlockNetworkImage(true);
        settings.setDomStorageEnabled(false);
        settings.setCacheMode(WebSettings.LOAD_NO_CACHE);
        settings.setSupportZoom(true);
        settings.setBuiltInZoomControls(true);
        settings.setDisplayZoomControls(false);
        settings.setUseWideViewPort(true);
        // Keep all document interaction inside the preview, including long-press and download actions.
        view.setOnLongClickListener(v -> true);
        view.setDownloadListener((url, agent, disposition, type, length) -> {});
        Dialog dialog = new Dialog(activity, android.R.style.Theme_DeviceDefault_DayNight);
        dialog.setOwnerActivity(activity);
        dialog.requestWindowFeature(Window.FEATURE_NO_TITLE);
        dialog.setTitle(title);
        LinearLayout content = new LinearLayout(dialog.getContext());
        content.setOrientation(LinearLayout.VERTICAL);
        content.setFitsSystemWindows(true);
        Toolbar toolbar = new Toolbar(dialog.getContext());
        toolbar.setTitle(title);
        toolbar.setMinimumHeight(Math.round(48 * activity.getResources().getDisplayMetrics().density));
        MenuItem close = toolbar.getMenu().add("Close");
        close.setShowAsAction(MenuItem.SHOW_AS_ACTION_ALWAYS | MenuItem.SHOW_AS_ACTION_WITH_TEXT);
        close.setOnMenuItemClickListener(item -> {
            dialog.dismiss();
            return true;
        });
        content.addView(toolbar, new LinearLayout.LayoutParams(-1, -2));
        content.addView(view, new LinearLayout.LayoutParams(-1, 0, 1f));
        dialog.setContentView(content);
        byte[] document = html.getBytes(StandardCharsets.UTF_8);
        Map<String, String> headers = new HashMap<>();
        headers.put("Content-Security-Policy", POLICY);
        headers.put("Cache-Control", "no-store");
        headers.put("Referrer-Policy", "no-referrer");
        headers.put("X-Content-Type-Options", "nosniff");
        view.setWebViewClient(new WebViewClient() {
            @Override public boolean shouldOverrideUrlLoading(WebView browser, WebResourceRequest request) {
                return true;
            }

            @Override public WebResourceResponse shouldInterceptRequest(WebView browser, WebResourceRequest request) {
                if (request.isForMainFrame() && DOCUMENT.equals(request.getUrl().toString())
                        && "GET".equals(request.getMethod())) {
                    return new WebResourceResponse("text/html", "UTF-8", 200, "OK",
                            headers, new ByteArrayInputStream(document));
                }
                return new WebResourceResponse("text/plain", "UTF-8", 403, "Blocked", Collections.emptyMap(), null);
            }

            @Override public boolean onRenderProcessGone(WebView browser, RenderProcessGoneDetail detail) {
                dialog.dismiss();
                return true;
            }
        });
        dialog.setOnDismissListener(ignored -> {
            if (view.getParent() instanceof ViewGroup parent) parent.removeView(view);
            view.destroy();
        });
        dialog.show();
        dialog.getWindow().setLayout(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT);
        view.loadUrl(DOCUMENT);
        return dialog;
    }

    private HtmlDesignPreview() {}
}
