package com.rustydoc;

import android.app.Activity;
import android.content.ClipData;
import android.content.Intent;
import android.content.SharedPreferences;
import android.content.pm.PackageManager;
import android.database.Cursor;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.graphics.Color;
import android.graphics.pdf.PdfRenderer;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.os.ParcelFileDescriptor;
import android.provider.OpenableColumns;
import android.view.View;
import android.webkit.JavascriptInterface;
import android.webkit.WebChromeClient;
import android.webkit.WebSettings;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import android.widget.Toast;

import org.json.JSONArray;
import org.json.JSONObject;

import java.io.File;
import java.io.FileOutputStream;
import java.io.InputStream;
import java.io.OutputStream;
import java.util.ArrayDeque;
import java.util.ArrayList;
import java.util.Iterator;
import java.util.List;
import java.util.Locale;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

public class MainActivity extends Activity {
    private static final int REQ_PICK = 3001;
    private static MainActivity instance;
    private static final Handler UI = new Handler(Looper.getMainLooper());
    private static final ArrayDeque<String> PENDING_DOCS = new ArrayDeque<>();

    private WebView web;
    private boolean pageReady;
    private SharedPreferences prefs;
    private ExecutorService io;

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        instance = this;
        prefs = getSharedPreferences("rustydoc", MODE_PRIVATE);
        io = Executors.newSingleThreadExecutor();

        web = new WebView(this);
        web.setBackgroundColor(Color.TRANSPARENT);
        setContentView(web);

        WebSettings s = web.getSettings();
        s.setJavaScriptEnabled(true);
        s.setDomStorageEnabled(true);
        s.setAllowFileAccess(true);
        s.setAllowFileAccessFromFileURLs(true);
        s.setAllowUniversalAccessFromFileURLs(false);
        s.setSupportZoom(true);
        s.setBuiltInZoomControls(true);
        s.setDisplayZoomControls(false);
        s.setMediaPlaybackRequiresUserGesture(false);
        s.setCacheMode(WebSettings.LOAD_NO_CACHE);

        web.addJavascriptInterface(new Bridge(), "Android");
        web.setWebChromeClient(new WebChromeClient());
        web.setWebViewClient(new WebViewClient() {
            @Override
            public void onPageFinished(WebView view, String url) {
                pageReady = true;
                flushDocs();
            }
        });
        web.loadUrl("file:///android_asset/www/index.html");
        handleIntent(getIntent());
    }

    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        setIntent(intent);
        handleIntent(intent);
    }

    @Override
    protected void onDestroy() {
        if (io != null) io.shutdown();
        if (web != null) {
            web.destroy();
            web = null;
        }
        instance = null;
        super.onDestroy();
    }

    @Override
    public void onBackPressed() {
        if (web != null && pageReady) {
            web.evaluateJavascript("window.handleBack ? window.handleBack() : false", value -> {
                if (!"true".equals(value)) finish();
            });
        } else {
            finish();
        }
    }

    @Override
    protected void onActivityResult(int requestCode, int resultCode, Intent data) {
        super.onActivityResult(requestCode, resultCode, data);
        if (requestCode != REQ_PICK || resultCode != RESULT_OK || data == null || data.getData() == null) {
            return;
        }
        final Uri uri = data.getData();
        io.execute(() -> {
            File f = copyUri(uri);
            if (f == null) return;
            JSONObject doc = processFile(f, queryName(uri), getContentResolver().getType(uri));
            dispatchDoc(doc);
        });
    }

    // ------------------------------------------------------------------ intents

    private void handleIntent(Intent intent) {
        if (intent == null) return;
        String action = intent.getAction();
        if (!Intent.ACTION_VIEW.equals(action) && !Intent.ACTION_SEND.equals(action)) return;
        Uri uri = intent.getData();
        if (uri == null && intent.getClipData() != null && intent.getClipData().getItemCount() > 0) {
            uri = intent.getClipData().getItemAt(0).getUri();
        }
        if (uri == null && intent.hasExtra(Intent.EXTRA_STREAM)) {
            Object extra = intent.getParcelableExtra(Intent.EXTRA_STREAM);
            if (extra instanceof Uri) uri = (Uri) extra;
        }
        if (uri == null) return;
        final Uri fUri = uri;
        io.execute(() -> {
            File f = copyUri(fUri);
            if (f == null) return;
            JSONObject doc = processFile(f, queryName(fUri), getContentResolver().getType(fUri));
            dispatchDoc(doc);
        });
    }

    // ------------------------------------------------------------------ documents

    private JSONObject processFile(File f, String displayName, String mime) {
        JSONObject doc = new JSONObject();
        try {
            String ext = ext(f.getName());
            doc.put("path", f.getAbsolutePath());
            doc.put("displayName", displayName == null ? f.getName() : displayName);
            doc.put("size", f.length());
            doc.put("ext", ext);
            if (mime != null) doc.put("mime", mime);
            if (ext.equals("pdf")) return pdfDoc(f, doc);
            if (isImage(ext)) return imageDoc(f, doc);
            if (isVideo(ext)) {
                doc.put("kind", "video");
                doc.put("url", Uri.fromFile(f).toString());
                return doc;
            }
            if (isAudio(ext)) {
                doc.put("kind", "audio");
                doc.put("url", Uri.fromFile(f).toString());
                return doc;
            }
            JSONObject core = new JSONObject(Core.analyze(f.getAbsolutePath()));
            Iterator<String> keys = core.keys();
            while (keys.hasNext()) {
                String k = keys.next();
                if (!doc.has(k) || k.equals("kind")) doc.put(k, core.get(k));
            }
            if (!doc.has("kind")) doc.put("kind", "unknown");
        } catch (Exception e) {
            try {
                doc.put("kind", "unknown");
                doc.put("error", e.toString());
            } catch (Exception ignored) {
            }
        }
        return doc;
    }

    private JSONObject pdfDoc(File f, JSONObject doc) throws Exception {
        doc.put("kind", "pdf");
        int count = 0;
        try (ParcelFileDescriptor pfd = ParcelFileDescriptor.open(f, ParcelFileDescriptor.MODE_READ_ONLY);
             PdfRenderer renderer = new PdfRenderer(pfd)) {
            count = renderer.getPageCount();
        }
        doc.put("url", Uri.fromFile(f).toString());
        doc.put("pageCount", count);
        try {
            doc.put("textPages", new JSONArray(Core.pdfText(f.getAbsolutePath())));
        } catch (Exception ignored) {
        }
        return doc;
    }

    /** Native fallback: renders PDF pages to JPEG when pdf.js cannot run. */
    private JSONArray renderPdfPages(File f) throws Exception {
        JSONArray pages = new JSONArray();
        try (ParcelFileDescriptor pfd = ParcelFileDescriptor.open(f, ParcelFileDescriptor.MODE_READ_ONLY);
             PdfRenderer renderer = new PdfRenderer(pfd)) {
            int limit = Math.min(renderer.getPageCount(), 200);
            File dir = new File(getCacheDir(), "pdf");
            if (!dir.exists()) dir.mkdirs();
            for (int i = 0; i < limit; i++) {
                try (PdfRenderer.Page page = renderer.openPage(i)) {
                    int width = 1240;
                    int height = (int) ((long) page.getHeight() * width / Math.max(1, page.getWidth()));
                    Bitmap bmp = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888);
                    bmp.eraseColor(Color.WHITE);
                    page.render(bmp, null, null, PdfRenderer.Page.RENDER_MODE_FOR_DISPLAY);
                    File out = new File(dir, "page-" + (i + 1) + ".jpg");
                    try (FileOutputStream os = new FileOutputStream(out)) {
                        bmp.compress(Bitmap.CompressFormat.JPEG, 85, os);
                    }
                    bmp.recycle();
                    pages.put(Uri.fromFile(out).toString());
                }
            }
        }
        return pages;
    }

    private JSONObject imageDoc(File f, JSONObject doc) throws Exception {
        BitmapFactory.Options bounds = new BitmapFactory.Options();
        bounds.inJustDecodeBounds = true;
        BitmapFactory.decodeFile(f.getAbsolutePath(), bounds);
        int sample = 1;
        while (bounds.outWidth / sample > 2048 || bounds.outHeight / sample > 2048) sample *= 2;
        BitmapFactory.Options opts = new BitmapFactory.Options();
        opts.inSampleSize = sample;
        Bitmap bmp = BitmapFactory.decodeFile(f.getAbsolutePath(), opts);
        if (bmp == null) {
            doc.put("kind", "unknown");
            return doc;
        }
        File dir = new File(getCacheDir(), "img");
        if (!dir.exists()) dir.mkdirs();
        File out = new File(dir, f.getName() + ".jpg");
        try (FileOutputStream os = new FileOutputStream(out)) {
            bmp.compress(Bitmap.CompressFormat.JPEG, 88, os);
        }
        doc.put("kind", "image");
        doc.put("url", Uri.fromFile(out).toString());
        doc.put("width", bmp.getWidth());
        doc.put("height", bmp.getHeight());
        bmp.recycle();
        return doc;
    }

    private void dispatchDoc(JSONObject doc) {
        addRecent(doc);
        UI.post(() -> deliverDoc(doc.toString()));
    }

    private void deliverDoc(String json) {
        if (web != null && pageReady) {
            web.evaluateJavascript("window.onDocument && window.onDocument(" + json + ")", null);
        } else {
            synchronized (PENDING_DOCS) {
                PENDING_DOCS.add(json);
            }
        }
    }

    private void flushDocs() {
        synchronized (PENDING_DOCS) {
            while (!PENDING_DOCS.isEmpty()) {
                String json = PENDING_DOCS.poll();
                if (json != null) {
                    web.evaluateJavascript("window.onDocument && window.onDocument(" + json + ")", null);
                }
            }
        }
    }

    // ------------------------------------------------------------------ recents

    private JSONArray recentsArray() {
        try {
            return new JSONArray(prefs.getString("recents", "[]"));
        } catch (Exception e) {
            return new JSONArray();
        }
    }

    private void addRecent(JSONObject doc) {
        try {
            String path = doc.optString("path");
            if (path.isEmpty()) return;
            JSONArray old = recentsArray();
            JSONArray out = new JSONArray();
            JSONObject item = new JSONObject();
            item.put("path", path);
            item.put("name", doc.optString("displayName", new File(path).getName()));
            item.put("kind", doc.optString("kind", "unknown"));
            item.put("size", doc.optLong("size"));
            item.put("time", System.currentTimeMillis());
            out.put(item);
            for (int i = 0; i < old.length() && out.length() < 30; i++) {
                JSONObject o = old.optJSONObject(i);
                if (o != null && !o.optString("path").equals(path)) out.put(o);
            }
            prefs.edit().putString("recents", out.toString()).apply();
        } catch (Exception ignored) {
        }
    }

    // ------------------------------------------------------------------ files

    private String queryName(Uri uri) {
        String name = null;
        try (Cursor c = getContentResolver().query(uri, null, null, null, null)) {
            if (c != null && c.moveToFirst()) {
                int idx = c.getColumnIndex(OpenableColumns.DISPLAY_NAME);
                if (idx >= 0) name = c.getString(idx);
            }
        } catch (Exception ignored) {
        }
        if (name == null) name = uri.getLastPathSegment();
        return name == null ? "file" : name;
    }

    private File copyUri(Uri uri) {
        try {
            File dir = new File(getCacheDir(), "open");
            if (!dir.exists()) dir.mkdirs();
            File out = unique(dir, queryName(uri));
            try (InputStream in = getContentResolver().openInputStream(uri);
                 OutputStream os = new FileOutputStream(out)) {
                if (in == null) return null;
                byte[] buf = new byte[64 * 1024];
                int r;
                while ((r = in.read(buf)) > 0) os.write(buf, 0, r);
            }
            return out;
        } catch (Exception e) {
            return null;
        }
    }

    private File unique(File dir, String name) {
        File f = new File(dir, name);
        if (!f.exists()) return f;
        String stem = name;
        String ext = "";
        int dot = name.lastIndexOf('.');
        if (dot > 0) {
            stem = name.substring(0, dot);
            ext = name.substring(dot);
        }
        for (int i = 1; i < 10000; i++) {
            f = new File(dir, stem + " (" + i + ")" + ext);
            if (!f.exists()) return f;
        }
        return new File(dir, System.currentTimeMillis() + "-" + name);
    }

    private static String ext(String name) {
        int dot = name.lastIndexOf('.');
        return dot < 0 ? "" : name.substring(dot + 1).toLowerCase(Locale.ROOT);
    }

    private static boolean isImage(String e) {
        return e.matches("jpg|jpeg|png|webp|gif|bmp|heic|heif|avif|ico|svg");
    }

    private static boolean isVideo(String e) {
        return e.matches("mp4|m4v|mov|mkv|webm|3gp|avi|flv|ts");
    }

    private static boolean isAudio(String e) {
        return e.matches("mp3|m4a|aac|flac|wav|ogg|opus|amr|mid|midi");
    }

    private void toast(String message) {
        runOnUiThread(() -> Toast.makeText(this, message, Toast.LENGTH_SHORT).show());
    }

    // ------------------------------------------------------------------ bridge

    public class Bridge {
        @JavascriptInterface
        public void pickFile() {
            runOnUiThread(() -> {
                Intent i = new Intent(Intent.ACTION_OPEN_DOCUMENT);
                i.addCategory(Intent.CATEGORY_OPENABLE);
                i.setType("*/*");
                startActivityForResult(i, REQ_PICK);
            });
        }

        @JavascriptInterface
        public String openPath(String path) {
            File f = new File(path);
            if (!f.exists()) return "{\"kind\":\"unknown\"}";
            return processFile(f, f.getName(), null).toString();
        }

        @JavascriptInterface
        public String extractZip(String zipPath, String entry) {
            return extractArchive(zipPath, entry);
        }

        @JavascriptInterface
        public String extractArchive(String archivePath, String entry) {
            File dir = new File(getCacheDir(), "archive");
            String out = Core.archiveExtract(archivePath, entry, dir.getAbsolutePath());
            if (out == null || out.isEmpty()) return "{\"kind\":\"unknown\"}";
            File f = new File(out);
            return processFile(f, f.getName(), null).toString();
        }

        @JavascriptInterface
        public String renderPdfPages(String path) {
            try {
                JSONObject o = new JSONObject();
                o.put("pages", MainActivity.this.renderPdfPages(new File(path)));
                return o.toString();
            } catch (Exception e) {
                return "{}";
            }
        }

        @JavascriptInterface
        public String getRecents() {
            return recentsArray().toString();
        }

        @JavascriptInterface
        public void clearRecents() {
            prefs.edit().putString("recents", "[]").apply();
        }

        @JavascriptInterface
        public void shareFile(String path) {
            runOnUiThread(() -> {
                try {
                    File f = new File(path);
                    Uri uri = SimpleFileProvider.uriFor(f);
                    Intent i = new Intent(Intent.ACTION_SEND);
                    i.setType("application/octet-stream");
                    i.putExtra(Intent.EXTRA_STREAM, uri);
                    i.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
                    startActivity(Intent.createChooser(i, "Share file"));
                } catch (Exception e) {
                    toast("Could not share this file");
                }
            });
        }

        @JavascriptInterface
        public String appInfo() {
            JSONObject o = new JSONObject();
            try {
                o.put("name", "RustyDoc");
                o.put("package", getPackageName());
                o.put("version", getPackageManager().getPackageInfo(getPackageName(), 0).versionName);
            } catch (Exception ignored) {
            }
            return o.toString();
        }

        @JavascriptInterface
        public void openUrl(String url) {
            runOnUiThread(() -> {
                try {
                    startActivity(new Intent(Intent.ACTION_VIEW, Uri.parse(url)));
                } catch (Exception ignored) {
                }
            });
        }

        @JavascriptInterface
        public void setBars(boolean dark) {            runOnUiThread(() -> {
                int color = Color.parseColor(dark ? "#14100C" : "#FBF7F2");
                getWindow().setStatusBarColor(color);
                getWindow().setNavigationBarColor(color);
                int flags = View.SYSTEM_UI_FLAG_LAYOUT_STABLE;
                if (!dark) {
                    flags |= View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR;
                    if (Build.VERSION.SDK_INT >= 26) flags |= View.SYSTEM_UI_FLAG_LIGHT_NAVIGATION_BAR;
                }
                getWindow().getDecorView().setSystemUiVisibility(flags);
            });
        }

        @JavascriptInterface
        public void toast(String message) {
            MainActivity.this.toast(message);
        }
    }
}
