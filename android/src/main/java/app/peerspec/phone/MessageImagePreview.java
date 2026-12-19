package app.peerspec.phone;

import android.app.Activity;
import android.app.AlertDialog;
import android.view.Gravity;
import android.view.View;
import android.widget.Button;
import android.widget.FrameLayout;
import android.widget.ImageView;
import android.widget.ProgressBar;
import android.widget.TextView;

import org.json.JSONObject;

import java.util.Collections;

/** Shows a saved attachment's metadata. Only a deliberate image preview downloads bytes. */
final class MessageImagePreview extends Button {
    private final Activity activity;
    private final ReaderImages images;
    private final ReaderImages.Source source;
    private final String messageId;
    private String revision;
    private String fileName;
    private long fileSize;
    private AlertDialog dialog;

    MessageImagePreview(Activity activity, ReaderImages images, ReaderImages.Source source, String messageId) {
        super(activity, null, android.R.attr.borderlessButtonStyle);
        this.activity = activity;
        this.images = images;
        this.source = source;
        this.messageId = messageId;
        setAllCaps(false);
        setMinHeight(Math.round(48 * getResources().getDisplayMetrics().density));
        setTextColor(activity.getColor(R.color.phone_accent));
        setOnClickListener(v -> open());
    }

    static ReaderImages.Source source(PhoneClient client, PhoneClient.SavedConnection target,
            String spec, String discussion) {
        return (messageId, revision, offset, cancellation) -> {
            JSONObject request = new JSONObject().put("op", "message_image").put("spec", spec)
                    .put("id", discussion).put("message_id", messageId).put("revision", revision).put("offset", offset);
            JSONObject response = client.request(target, request, cancellation);
            if (!response.optBoolean("ok")) throw new ReaderImages.Refused("This image is unavailable.");
            return response.getJSONObject("data");
        };
    }

    void bind(JSONObject attachment, boolean withdrawn) {
        boolean shown = attachment != null && !withdrawn;
        String next = shown ? attachment.optString("revision", null) : null;
        String name = shown ? attachment.optString("name", null) : null;
        long size = shown ? attachment.optLong("bytes", -1) : -1;
        if (dialog != null && (!java.util.Objects.equals(next, revision)
                || !java.util.Objects.equals(name, fileName) || size != fileSize)) dialog.dismiss();
        revision = next;
        fileName = name;
        fileSize = size;
        boolean file = next == null && name != null && !name.trim().isEmpty() && size > 0;
        boolean valid = file || !messageId.isEmpty() && ReaderImageData.validRevision(revision);
        setEnabled(valid);
        String label = file ? name + " · " + android.text.format.Formatter.formatShortFileSize(activity, size)
                : name == null ? "View image" : "View image · " + name;
        if (!valid) label = "Attachment unavailable";
        if (!label.contentEquals(getText())) setText(label);
        setVisibility(shown ? VISIBLE : GONE);
    }

    private void open() {
        if (dialog != null || !isEnabled() || !isAttachedToWindow()) return;
        if (revision == null) {
            dialog = new AlertDialog.Builder(activity).setTitle(fileName)
                    .setMessage(android.text.format.Formatter.formatFileSize(activity, fileSize)
                            + " · Open this file in PeerSpec on your PC.")
                    .setPositiveButton("Close", null).create();
            dialog.setOnDismissListener(ignored -> dialog = null);
            dialog.show();
            return;
        }
        FrameLayout content = new FrameLayout(activity);
        var metrics = getResources().getDisplayMetrics();
        int width = metrics.widthPixels, height = Math.max(1, metrics.heightPixels * 3 / 5);
        content.setMinimumHeight(height);
        content.addView(new ProgressBar(activity), new FrameLayout.LayoutParams(-2, -2, Gravity.CENTER));
        dialog = new AlertDialog.Builder(activity).setTitle("Message image")
                .setView(content).setNegativeButton("Close", null).create();
        dialog.setOnDismissListener(ignored -> {
            dialog = null;
            images.dismiss(source);
        });
        dialog.show();
        var job = new ReaderImages.Job(messageId, revision, width, height, bitmap -> {
            ImageView picture = new ImageView(activity);
            picture.setImageBitmap(bitmap);
            picture.setContentDescription("Message image");
            content.removeAllViews();
            content.addView(picture, new FrameLayout.LayoutParams(-1, -1));
        }, failure -> {
            TextView text = new TextView(activity);
            text.setText("Image unavailable. Close and try again.");
            text.setGravity(Gravity.CENTER);
            content.removeAllViews();
            content.addView(text, new FrameLayout.LayoutParams(-1, -1));
        });
        images.show(source, Collections.singletonList(job), ReaderImages.FILE_PIXELS);
    }

    @Override protected void onDetachedFromWindow() {
        if (dialog != null) dialog.dismiss();
        super.onDetachedFromWindow();
    }
}
