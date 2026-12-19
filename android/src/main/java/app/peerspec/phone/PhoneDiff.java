package app.peerspec.phone;

import android.content.Context;
import android.text.SpannableString;
import android.text.Spanned;
import android.text.style.ForegroundColorSpan;

/** Style the PC's bounded plain text without interpreting any file content as markup. */
final class PhoneDiff {
    static CharSequence colorLines(Context context, String diff) {
        if (diff.isEmpty()) return "No text differences.";
        SpannableString lines = new SpannableString(diff);
        for (int start = 0; start < diff.length();) {
            int end = diff.indexOf('\n', start);
            if (end < 0) end = diff.length();
            int color = switch (diff.charAt(start)) {
                case '+' -> R.color.phone_added;
                case '-' -> R.color.phone_removed;
                case '@' -> R.color.phone_accent;
                default -> 0;
            };
            if (color != 0) lines.setSpan(new ForegroundColorSpan(context.getColor(color)),
                    start, end, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE);
            start = end + 1;
        }
        return lines;
    }

    private PhoneDiff() {}
}
