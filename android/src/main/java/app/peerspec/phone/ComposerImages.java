package app.peerspec.phone;

import android.app.Activity;
import android.app.AlertDialog;
import android.content.ActivityNotFoundException;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.ContentResolver;
import android.content.Intent;
import android.content.SharedPreferences;
import android.graphics.Bitmap;
import android.graphics.drawable.GradientDrawable;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.provider.MediaStore;
import android.text.TextUtils;
import android.text.format.Formatter;
import android.view.Gravity;
import android.view.View;
import android.widget.Button;
import android.widget.FrameLayout;
import android.widget.HorizontalScrollView;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.PopupMenu;
import android.widget.TextView;

import java.io.File;
import java.io.FileInputStream;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.util.ArrayList;
import java.util.Collections;
import java.util.HashSet;
import java.util.List;
import java.util.Set;
import java.util.concurrent.LinkedBlockingQueue;
import java.util.concurrent.ThreadPoolExecutor;
import java.util.concurrent.TimeUnit;

/** The current draft's attachment strip. Picker results always belong to the originating PC and
 * conversation, even after Android recreates the activity while the picker is open. */
final class ComposerImages {
    static final int PICK_IMAGE = 43;
    static final int PICK_FILES = 44;
    static final int CAPTURE_IMAGE = 45;
    private static final String PICKER_OWNER = "image_picker_owner";
    private static final String PICKER_REQUEST = "attachment_picker_request";
    private static final String CAPTURE_LEAF = "attachment_capture_leaf";
    private static final String REMOVE = "Remove attachment";
    // Serialize draft writes and restores across rotation. No persistent thread or activity reference.
    private static final ThreadPoolExecutor IO = new ThreadPoolExecutor(0, 1, 15, TimeUnit.SECONDS,
            new LinkedBlockingQueue<>());
    // Main thread only. A replacement activity can bind before the old one's first file is saved.
    private static final Set<String> PENDING_IMPORTS = new HashSet<>();

    private final Activity activity;
    private final ImageDrafts drafts;
    private final Runnable changed;
    private String imageError;
    private String picking;
    private int pickerRequest;
    private File capture;
    private String importing;
    private String draft;
    private List<ImageDrafts.Entry> entries = Collections.emptyList();
    private HorizontalScrollView strip;
    private LinearLayout thumbnails;
    private TextView details;
    private PhoneIconButton attach;
    private AlertDialog dialog;
    private boolean loading;
    private boolean sending;

    ComposerImages(Activity activity, Bundle state, Runnable changed) {
        this.activity = activity;
        drafts = new ImageDrafts(activity.getApplicationContext(), activity.getPreferences(Activity.MODE_PRIVATE));
        this.changed = changed;
        if (state != null && state.containsKey(PICKER_OWNER)) {
            picking = state.getString(PICKER_OWNER);
            pickerRequest = state.getInt(PICKER_REQUEST, PICK_IMAGE);
            String leaf = state.getString(CAPTURE_LEAF);
            if (pickerRequest == CAPTURE_IMAGE && leaf != null && leaf.matches("capture-[0-9]+\\.jpg")) {
                capture = new File(activity.getCacheDir(), leaf);
            }
        }
    }

    void savePicker(Bundle state) {
        if (picking == null) return;
        state.putString(PICKER_OWNER, picking);
        state.putInt(PICKER_REQUEST, pickerRequest);
        if (capture != null) state.putString(CAPTURE_LEAF, capture.getName());
    }

    private static String ownerId(String draftKey) {
        return ChatAttachment.digest(draftKey.getBytes(StandardCharsets.UTF_8));
    }

    boolean hasDraft(String draftKey) {
        String owner = ownerId(draftKey);
        return owner.equals(picking) || hasImages(owner);
    }

    private boolean hasImages(String owner) {
        return PENDING_IMPORTS.contains(owner) || drafts.contains(owner);
    }

    PhoneIconButton bind(String draftKey, LinearLayout dock) {
        draft = ownerId(draftKey);
        int color = activity.getColor(R.color.phone_text_secondary);
        attach = new PhoneIconButton(activity, PhoneIconButton.Kind.ATTACH, "Add attachment", color);
        attach.setOnClickListener(this::showSources);
        strip = new HorizontalScrollView(activity);
        strip.setPaddingRelative(dp(8), dp(6), dp(8), 0);
        thumbnails = new LinearLayout(activity);
        thumbnails.setGravity(Gravity.CENTER_VERTICAL);
        strip.addView(thumbnails);
        dock.addView(strip, new LinearLayout.LayoutParams(-1, -2));
        details = new TextView(activity);
        details.setTextSize(13);
        details.setTextColor(color);
        details.setPaddingRelative(dp(12), dp(4), dp(8), 0);
        details.setAccessibilityLiveRegion(View.ACCESSIBILITY_LIVE_REGION_POLITE);
        dock.addView(details, new LinearLayout.LayoutParams(-1, -2));
        restore();
        return attach;
    }

    void unbind() {
        if (dialog != null) dialog.dismiss();
        draft = null;
        entries = Collections.emptyList();
        loading = sending = false;
        imageError = null;
        strip = null;
        thumbnails = null;
        details = null;
        attach = null;
    }

    List<ChatAttachment> selected() {
        List<ChatAttachment> selected = new ArrayList<>(entries.size());
        for (ImageDrafts.Entry entry : entries) {
            if (entry.attachment() == null) throw new IllegalStateException("Unavailable attachment");
            selected.add(entry.attachment());
        }
        return Collections.unmodifiableList(selected);
    }

    boolean blocksSend() {
        return loading || draft != null && draft.equals(picking) || entries.stream().anyMatch(e -> e.attachment() == null);
    }

    void setSending(boolean value) {
        if (value) imageError = null;
        sending = value;
        update();
    }

    void clearAfterSend(SharedPreferences.Editor edit) {
        if (draft != null) keep(edit, Collections.emptyList());
    }

    private void remove(View anchor, int index) {
        if (!anchor.isAttachedToWindow() || anchor.getParent() != thumbnails || sending || loading) return;
        List<ImageDrafts.Entry> remaining = new ArrayList<>(entries);
        remaining.remove(index);
        SharedPreferences.Editor edit = drafts.edit();
        keep(edit, remaining);
        edit.apply();
    }

    private void keep(SharedPreferences.Editor edit, List<ImageDrafts.Entry> remaining) {
        imageError = null;
        String owner = draft;
        List<ImageDrafts.Entry> before = entries;
        drafts.saveReferences(edit, owner, remaining);
        IO.execute(() -> {
            try {
                drafts.deleteUnused(owner, before, remaining);
            } catch (IOException | SecurityException error) {
                activity.runOnUiThread(() -> {
                    if (owner.equals(draft)) failed("Couldn’t remove the local attachment copy.");
                });
            }
        });
        show(remaining);
    }

    private void showSources(View anchor) {
        PopupMenu menu = new PopupMenu(activity, anchor);
        menu.getMenu().add(0, PICK_IMAGE, 0, "Upload photo");
        menu.getMenu().add(0, PICK_FILES, 1, "Upload file");
        menu.getMenu().add(0, CAPTURE_IMAGE, 2, "Camera");
        menu.setOnMenuItemClickListener(item -> {
            if (anchor != attach || !anchor.isEnabled() || !anchor.isAttachedToWindow()) return true;
            pick(item.getItemId());
            return true;
        });
        menu.show();
    }

    static boolean handles(int request) {
        return request == PICK_IMAGE || request == PICK_FILES || request == CAPTURE_IMAGE;
    }

    private void pick(int request) {
        int slots = PhoneRequestFrame.MAX_ATTACHMENTS - entries.size();
        picking = draft;
        pickerRequest = request;
        try {
            Intent intent;
            if (request == CAPTURE_IMAGE) {
                capture = File.createTempFile("capture-", ".jpg", activity.getCacheDir());
                intent = new Intent(activity, PhotoCaptureActivity.class)
                        .putExtra(PhotoCaptureActivity.EXTRA_FILE, capture.getName());
            } else if (request == PICK_IMAGE && Build.VERSION.SDK_INT >= 33) {
                intent = new Intent(MediaStore.ACTION_PICK_IMAGES).setType("image/*");
                int max = Math.min(slots, MediaStore.getPickImagesMaxLimit());
                if (max > 1) intent.putExtra(MediaStore.EXTRA_PICK_IMAGES_MAX, max);
            } else {
                intent = new Intent(Intent.ACTION_OPEN_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE)
                        .setType(request == PICK_FILES ? "*/*" : "image/*")
                        .putExtra(Intent.EXTRA_ALLOW_MULTIPLE, slots > 1)
                        .putExtra(Intent.EXTRA_LOCAL_ONLY, true);
                if (request == PICK_IMAGE) intent.putExtra(Intent.EXTRA_MIME_TYPES,
                        new String[]{"image/png", "image/jpeg", "image/webp"});
            }
            activity.startActivityForResult(intent, request);
        } catch (ActivityNotFoundException | SecurityException | IOException error) {
            picking = null;
            failed(request == CAPTURE_IMAGE ? "Couldn’t open the camera." : "No system picker is available.");
            discardCapture(draft, capture);
            capture = null;
        }
        update();
        changed.run();
    }

    void picked(int request, int result, Intent data) {
        if (picking == null || pickerRequest != request) return;
        String owner = picking;
        picking = null;
        File photo = capture;
        capture = null;
        if (result == Activity.RESULT_OK) {
            if (request == CAPTURE_IMAGE && photo != null) {
                append(owner, Collections.singletonList(() -> {
                    try (FileInputStream input = new FileInputStream(photo)) {
                        return ChatImage.prepare(input);
                    }
                }));
            } else if (request != CAPTURE_IMAGE && data != null) {
                add(owner, data.getClipData(), data.getData(), request == PICK_FILES);
            } else if (owner.equals(draft)) {
                failed("Couldn’t read the attachment. Try again.");
            }
        }
        discardCapture(owner, photo);
        update();
        changed.run();
    }

    private void discardCapture(String owner, File photo) {
        if (photo == null) return;
        // Always queued after the import, including a failed or cancelled request.
        IO.execute(() -> {
            try {
                Files.deleteIfExists(photo.toPath());
            } catch (IOException | SecurityException error) {
                activity.runOnUiThread(() -> {
                    if (owner.equals(draft)) failed("Couldn’t remove the temporary photo.");
                });
            }
        });
    }

    /** Android 12+ delivers clipboard and keyboard images directly to the focused editor. */
    void enableImagePaste(android.widget.EditText editor) {
        if (Build.VERSION.SDK_INT < 31) return;
        editor.setOnReceiveContentListener(new String[]{"image/png", "image/jpeg", "image/webp"}, (view, payload) -> {
            int source = payload.getSource();
            if (source != android.view.ContentInfo.SOURCE_CLIPBOARD
                    && source != android.view.ContentInfo.SOURCE_INPUT_METHOD) return payload;
            if (!view.isAttachedToWindow() || !paste(payload.getClip())) return payload;
            // The payload owns the temporary URI grant. Keep it alive through the queued copy.
            IO.execute(() -> java.lang.ref.Reference.reachabilityFence(payload));
            return null;
        });
    }

    /** Older editors need to fetch the clip themselves on an explicit paste gesture. */
    boolean pasteImage() {
        try {
            return paste(activity.getSystemService(ClipboardManager.class).getPrimaryClip());
        } catch (SecurityException denied) {
            failed("Couldn’t read the clipboard. Choose an image instead.");
            return true;
        }
    }

    private boolean paste(ClipData clip) {
        if (clip == null || !clip.getDescription().hasMimeType("image/*")) return false;
        if (draft == null || sending) return true;
        if (entries.size() == PhoneRequestFrame.MAX_ATTACHMENTS) failed(ImageDrafts.COUNT_ERROR);
        else if (!attach.isEnabled()) failed("Finish preparing or removing attachments before pasting.");
        else add(draft, clip, null, false);
        return true;
    }

    private void add(String owner, ClipData clip, Uri single, boolean files) {
        int count = clip == null ? 1 : clip.getItemCount();
        List<ImageDrafts.Source> sources = new ArrayList<>();
        if (count <= PhoneRequestFrame.MAX_ATTACHMENTS) {
            for (int i = 0; i < count; i++) {
                Uri uri = clip == null ? single : clip.getItemAt(i).getUri();
                if (uri == null || !ContentResolver.SCHEME_CONTENT.equals(uri.getScheme())) break;
                sources.add(() -> ChatAttachment.pick(activity.getContentResolver(), uri, files));
            }
        }
        if (sources.isEmpty() || sources.size() != count) {
            if (owner.equals(draft)) failed(count > PhoneRequestFrame.MAX_ATTACHMENTS
                    ? ImageDrafts.COUNT_ERROR : "Choose attachments from the system picker.");
            update();
            changed.run();
            return;
        }
        append(owner, sources);
    }

    private void append(String owner, List<ImageDrafts.Source> sources) {
        if (!PENDING_IMPORTS.add(owner)) {
            if (owner.equals(draft)) failed("Finish preparing the previous attachments before adding more.");
            update();
            changed.run();
            return;
        }
        importing = owner;
        List<ImageDrafts.Entry> cached = owner.equals(draft) ? entries : Collections.emptyList();
        if (owner.equals(draft)) {
            imageError = null;
            loading = true;
        }
        update();
        changed.run();
        IO.execute(() -> {
            try {
                List<ImageDrafts.Entry> next = drafts.append(owner, cached, sources);
                activity.runOnUiThread(() -> finishImport(owner, next, null));
            } catch (IOException | SecurityException | IllegalArgumentException error) {
                String reason = error instanceof ImageDrafts.Rejected ? error.getMessage()
                        : "Couldn’t add the selection. Choose readable files or still PNG, JPEG or WebP photos up to 8 MiB and 16 megapixels.";
                activity.runOnUiThread(() -> finishImport(owner, null, reason));
            }
        });
    }

    private void finishImport(String owner, List<ImageDrafts.Entry> next, String reason) {
        PENDING_IMPORTS.remove(owner);
        importing = null;
        if (!owner.equals(draft)) {
            update();
        } else if (next != null) {
            show(next);
            HorizontalScrollView bound = strip;
            bound.post(() -> { if (bound == strip) strip.smoothScrollTo(thumbnails.getWidth(), 0); });
        } else {
            // A picker can return before the thread and its previous attachments have reloaded.
            restore();
            failed(reason);
        }
    }

    private void restore() {
        // Do not queue a text-only draft behind another conversation's content provider.
        if (!hasImages(draft)) {
            show(Collections.emptyList());
            return;
        }
        loading = true;
        update();
        if (draft.equals(importing)) return;
        String owner = draft;
        LinearLayout bound = thumbnails;
        IO.execute(() -> {
            List<ImageDrafts.Entry> restored = drafts.load(owner);
            activity.runOnUiThread(() -> {
                if (bound == thumbnails && !owner.equals(importing)) show(restored);
            });
        });
    }

    private void show(List<ImageDrafts.Entry> next) {
        loading = false;
        entries = next;
        thumbnails.removeAllViews();
        for (int i = 0; i < entries.size(); i++) {
            int index = i;
            ImageDrafts.Entry entry = entries.get(i);
            String position = (index + 1) + " of " + entries.size();
            View tile;
            if (entry.attachment() == null) {
                Button missing = new Button(activity, null, android.R.attr.borderlessButtonStyle);
                missing.setText("Attachment " + (index + 1) + " unavailable");
                missing.setAllCaps(false);
                missing.setOnClickListener(v -> removalMenu(v, index));
                tile = missing;
            } else if (entry.attachment() instanceof ChatImage photo) {
                ImageView picture = new ImageView(activity);
                picture.setContentDescription("View image " + position);
                picture.setScaleType(ImageView.ScaleType.CENTER_CROP);
                picture.setImageBitmap(photo.thumbnail());
                picture.setClipToOutline(true);
                picture.setOnClickListener(v -> preview(v, index, "Image " + position, photo));
                tile = picture;
            } else {
                tile = fileTile(entry.attachment(), position, index);
            }
            GradientDrawable shape = new GradientDrawable();
            shape.setColor(activity.getColor(R.color.phone_pill));
            shape.setCornerRadius(dp(10));
            tile.setBackground(shape);
            tile.setFocusable(true);
            tile.setOnLongClickListener(v -> { removalMenu(v, index); return true; });
            tile.setMinimumHeight(dp(76));
            var size = new LinearLayout.LayoutParams(tile instanceof ImageView ? dp(76) : -2,
                    tile instanceof ImageView ? dp(76) : -2);
            if (i != 0) size.setMarginStart(dp(8));
            thumbnails.addView(tile, size);
        }
        update();
        changed.run();
    }

    private View fileTile(ChatAttachment file, String position, int index) {
        LinearLayout tile = new LinearLayout(activity);
        tile.setOrientation(LinearLayout.VERTICAL);
        tile.setGravity(Gravity.CENTER_VERTICAL);
        tile.setPaddingRelative(dp(12), dp(6), dp(12), dp(6));
        TextView label = new TextView(activity);
        label.setText(file.name());
        label.setSingleLine();
        label.setMaxWidth(dp(154));
        label.setEllipsize(TextUtils.TruncateAt.MIDDLE);
        tile.addView(label);
        String size = Formatter.formatFileSize(activity, file.bytes().length);
        TextView detail = new TextView(activity);
        detail.setText(size);
        detail.setTextColor(activity.getColor(R.color.phone_text_secondary));
        detail.setTextSize(12);
        tile.addView(detail);
        tile.setContentDescription("File " + position + ", " + file.name() + ", " + size);
        tile.setOnClickListener(v -> showPreview(v, index, new AlertDialog.Builder(activity)
                .setTitle("File " + position).setMessage(file.name() + "\n" + size)));
        return tile;
    }

    private void removalMenu(View anchor, int index) {
        PopupMenu menu = new PopupMenu(activity, anchor);
        menu.getMenu().add(REMOVE).setOnMenuItemClickListener(item -> { remove(anchor, index); return true; });
        menu.show();
    }

    private void preview(View anchor, int index, String title, ChatImage image) {
        if (dialog != null) return;
        ImageView picture = new ImageView(activity);
        picture.setContentDescription(title);
        picture.setImageBitmap(image.thumbnail());
        FrameLayout frame = new FrameLayout(activity);
        int height = activity.getResources().getDisplayMetrics().heightPixels * 3 / 5;
        frame.addView(picture, new FrameLayout.LayoutParams(-1, height));
        AlertDialog current = showPreview(anchor, index, new AlertDialog.Builder(activity).setTitle(title).setView(frame));
        IO.execute(() -> {
            try {
                Bitmap larger = image.preview();
                activity.runOnUiThread(() -> {
                    if (dialog == current) picture.setImageBitmap(larger);
                    else larger.recycle();
                });
            } catch (IOException | IllegalArgumentException invalid) {
                activity.runOnUiThread(() -> {
                    if (dialog == current) current.setTitle(title + " · Preview unavailable");
                });
            }
        });
    }

    private AlertDialog showPreview(View anchor, int index, AlertDialog.Builder builder) {
        AlertDialog current = builder.setNegativeButton("Close", null)
                .setPositiveButton(REMOVE, (ignored, which) -> remove(anchor, index)).create();
        dialog = current;
        current.setOnDismissListener(ignored -> { if (dialog == current) dialog = null; });
        current.show();
        return current;
    }

    private void failed(String reason) {
        imageError = reason;
        update();
    }

    private void update() {
        if (strip == null) return;
        attach.setEnabled(!sending && !blocksSend() && picking == null && importing == null
                && entries.size() < PhoneRequestFrame.MAX_ATTACHMENTS);
        strip.setVisibility(entries.isEmpty() ? View.GONE : View.VISIBLE);
        for (int i = 0; i < thumbnails.getChildCount(); i++) {
            thumbnails.getChildAt(i).setEnabled(!sending && !loading && picking == null);
        }
        String message = imageError;
        if (entries.stream().anyMatch(e -> e.attachment() == null)) message = "Open an unavailable attachment to remove it.";
        details.setVisibility(message == null ? View.GONE : View.VISIBLE);
        details.setText(message);
    }

    private int dp(int value) { return Math.round(value * activity.getResources().getDisplayMetrics().density); }
}
