package app.peerspec.phone;

import android.content.Context;
import android.graphics.Rect;
import android.graphics.Typeface;
import android.text.Html;
import android.text.Layout;
import android.text.Spannable;
import android.text.SpannableString;
import android.text.style.ClickableSpan;
import android.text.style.TypefaceSpan;
import android.text.style.URLSpan;
import android.view.GestureDetector;
import android.view.MotionEvent;
import android.view.View;
import android.view.accessibility.AccessibilityNodeInfo;
import android.widget.HorizontalScrollView;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.TableLayout;
import android.widget.TableRow;
import android.widget.TextView;

import org.jsoup.Jsoup;
import org.jsoup.nodes.Element;
import org.jsoup.nodes.Node;
import org.jsoup.parser.Parser;

import java.util.ArrayDeque;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.function.Consumer;
import java.util.function.Function;
import java.util.function.Supplier;

/** Native, selectable presentation of one authenticated Markdown revision. Table overflow
 * scrolls independently from the page. No HTML resource or link is loaded by this view. */
final class MarkdownReader extends LinearLayout {
    private record Heading(String title, String id, String slug, TextView view, int offset) {}
    private final List<Heading> headings = new ArrayList<>();
    private final List<ReaderImages.Job> images = new ArrayList<>();
    private final Map<String, ReaderLink> links = new HashMap<>();
    private final ReaderImageMarkup.Document document;
    private final Supplier<TextView> selectable;
    private final Function<String, String> normalize;
    private final Consumer<ReaderLink> follow;
    private final int contentWidth;

    MarkdownReader(Context context, ReaderImageMarkup.Document document, int width,
                   Supplier<TextView> selectable, Function<String, String> normalize, Consumer<ReaderLink> follow) {
        super(context);
        this.document = document;
        this.selectable = selectable;
        this.normalize = normalize;
        this.follow = follow;
        setOrientation(VERTICAL);
        setPadding(dp(10), dp(12), dp(10), dp(12));
        contentWidth = Math.max(1, width - getPaddingLeft() - getPaddingRight());
        var parsed = Jsoup.parse(document.html(), "", Parser.htmlParser().setMaxDepth(128));
        parsed.outputSettings().prettyPrint(false);
        Element body = parsed.body();
        for (Element a : body.select("a")) {
            ReaderLink target = ReaderLink.from(a);
            a.removeAttr("href");
            if (target != null) {
                String key = "reader-link-" + links.size();
                links.put(key, target);
                a.attr("href", key);
            }
        }
        // Large tables retain every cell in a compact text representation without allocating
        // thousands of Android views. A table inside a quote or list keeps its surrounding prose.
        int remainingCells = 512;
        for (Element table : body.select("table")) {
            int cells = table.select("th, td").size();
            if (cells == 0 || cells > remainingCells || table.parent() != body) {
                for (Element row : table.select("tr")) {
                    row.tagName("p");
                    boolean first = true;
                    for (Element cell : row.children()) {
                        if (!first) cell.prependText(" · ");
                        first = false;
                        cell.tagName(cell.normalName().equals("th") ? "strong" : "span");
                    }
                }
                table.tagName("div");
            } else remainingCells -= cells;
        }
        Element prose = new Element("div");
        for (Node node : new ArrayList<>(body.childNodes())) {
            if (node instanceof Element table && table.normalName().equals("table")) {
                addProse(prose);
                prose.empty();
                addTable(table);
            } else prose.appendChild(node);
        }
        addProse(prose);
    }

    List<ReaderImages.Job> images() { return images; }
    String[] headings() { return headings.stream().map(Heading::title).toArray(String[]::new); }

    boolean scrollTo(ScrollView scroll, String fragment) {
        for (Heading heading : headings) {
            if (fragment.equals(heading.slug()) || fragment.equals(heading.id())) {
                scrollTo(scroll, heading);
                return true;
            }
        }
        return false;
    }

    void scrollTo(ScrollView scroll, int which) { scrollTo(scroll, headings.get(which)); }

    private void scrollTo(ScrollView scroll, Heading heading) {
        TextView view = heading.view();
        Layout layout = view.getLayout();
        if (layout == null) return;
        int y = view.getTotalPaddingTop() + layout.getLineTop(layout.getLineForOffset(heading.offset()));
        Rect position = new Rect(0, y, 1, y + 1);
        scroll.offsetDescendantRectToMyCoords(view, position);
        scroll.scrollTo(0, position.top);
    }

    private void addProse(Element section) {
        // Mark the actual heading ranges through HTML conversion and inline image replacement.
        // The same words often appear first in a table of contents or in ordinary prose.
        var titles = section.select("h1,h2,h3,h4,h5,h6");
        for (Element heading : titles) {
            Element range = new Element("psheading");
            range.appendChildren(new ArrayList<>(heading.childNodes()));
            heading.appendChild(range);
        }
        String html = section.html();
        if (html.trim().isEmpty()) return;
        var remaining = new ArrayDeque<>(titles);
        Html.TagHandler ranges = (opening, tag, output, parser) -> {
            if (!"psheading".equalsIgnoreCase(tag) || remaining.isEmpty()) return;
            Element heading = opening ? remaining.peek() : remaining.remove();
            if (opening) {
                output.setSpan(heading, output.length(), output.length(), Spannable.SPAN_MARK_MARK);
            } else {
                int start = output.getSpanStart(heading);
                if (start >= 0 && start < output.length()) {
                    output.setSpan(heading, start, output.length(), Spannable.SPAN_EXCLUSIVE_EXCLUSIVE);
                }
            }
        };
        TextView text = selectable.get();
        bind(text, html, contentWidth, ranges);
        addView(text, new LayoutParams(-1, -2));
        Spannable content = (Spannable) text.getText();
        for (Element h : titles) {
            int start = content.getSpanStart(h), endOffset = content.getSpanEnd(h);
            content.removeSpan(h);
            if (start < 0 || start == endOffset) continue;
            String title = content.subSequence(start, endOffset).toString().trim();
            if (title.isEmpty()) continue;
            Element slug = h.selectFirst("span[id]");
            headings.add(new Heading(title, h.id(), slug == null ? "" : slug.id(), text, start));
            content.setSpan(new TypefaceSpan("sans-serif"), start, endOffset, Spannable.SPAN_EXCLUSIVE_EXCLUSIVE);
            if (start > 0) {
                android.text.style.LineHeightSpan spaceBefore = (t, line, end, spanY, y, fm) -> {
                    if (line == start) {
                        fm.ascent -= dp(12);
                        fm.top = Math.min(fm.top, fm.ascent);
                    }
                };
                content.setSpan(spaceBefore, start, endOffset, Spannable.SPAN_EXCLUSIVE_EXCLUSIVE);
            }
        }
    }

    private void addTable(Element table) {
        HorizontalScrollView overflow = new HorizontalScrollView(getContext());
        overflow.setFillViewport(true);
        TableLayout grid = new TableLayout(getContext());
        grid.setStretchAllColumns(true);
        int rowIndex = 0, columns = 0;
        for (Element tr : table.select("tr")) {
            if (tr.childrenSize() == 0) continue;
            TableRow row = new TableRow(getContext());
            boolean header = tr.selectFirst("th") != null;
            if (header) row.setBackgroundColor(getContext().getColor(R.color.phone_accent_surface));
            for (Element cell : tr.children()) {
                if (!cell.normalName().equals("td") && !cell.normalName().equals("th")) continue;
                final int r = rowIndex, c = row.getChildCount();
                TextView text = selectable.get();
                text.setTextSize(15);
                text.setPadding(dp(10), dp(7), dp(10), dp(7));
                int max = Math.max(dp(96), Math.min(dp(300), contentWidth * 2 / 3));
                text.setMaxWidth(max);
                if (cell.normalName().equals("th")) {
                    text.setTypeface(Typeface.DEFAULT, Typeface.BOLD);
                    text.setAccessibilityHeading(true);
                }
                text.setAccessibilityDelegate(new View.AccessibilityDelegate() {
                    @Override public void onInitializeAccessibilityNodeInfo(View host, AccessibilityNodeInfo info) {
                        super.onInitializeAccessibilityNodeInfo(host, info);
                        info.setCollectionItemInfo(AccessibilityNodeInfo.CollectionItemInfo.obtain(
                                r, 1, c, 1, host.isAccessibilityHeading(), false));
                    }
                });
                bind(text, cell.html(), Math.max(1, max - 2 * dp(10)), null);
                row.addView(text);
            }
            if (row.getChildCount() == 0) continue;
            rowIndex++;
            columns = Math.max(columns, row.getChildCount());
            grid.addView(row);
            View rule = new View(getContext());
            rule.setBackgroundColor(getContext().getColor(R.color.phone_pill));
            grid.addView(rule, new TableLayout.LayoutParams(-1, dp(1)));
        }
        final int rowCount = rowIndex, columnCount = columns;
        grid.setAccessibilityDelegate(new View.AccessibilityDelegate() {
            @Override public void onInitializeAccessibilityNodeInfo(View host, AccessibilityNodeInfo info) {
                super.onInitializeAccessibilityNodeInfo(host, info);
                info.setCollectionInfo(AccessibilityNodeInfo.CollectionInfo.obtain(rowCount, columnCount, false));
            }
        });
        overflow.addView(grid);
        LayoutParams position = new LayoutParams(-1, -2);
        position.setMargins(0, dp(4), 0, dp(8));
        addView(overflow, position);
    }

    private void bind(TextView view, String html, int width, Html.TagHandler ranges) {
        Spannable text = new SpannableString(Html.fromHtml(normalize.apply(html), Html.FROM_HTML_MODE_COMPACT, null, ranges));
        URLSpan[] spans = text.getSpans(0, text.length(), URLSpan.class);
        for (URLSpan span : spans) {
            int start = text.getSpanStart(span), end = text.getSpanEnd(span);
            ReaderLink target = links.get(span.getURL());
            text.removeSpan(span);
            if (target != null) text.setSpan(new ClickableSpan() {
                @Override public void onClick(View widget) { follow.accept(target); }
            }, start, end, Spannable.SPAN_EXCLUSIVE_EXCLUSIVE);
        }
        images.addAll(InlineImagePreview.bind(view, text, document, width, dp(152)));
        if (spans.length == 0) return;
        // Preserve Android's ordinary long-press selection and drag handles. LinkMovementMethod
        // would replace the movement method installed by setTextIsSelectable.
        GestureDetector taps = new GestureDetector(getContext(), new GestureDetector.SimpleOnGestureListener() {
            @Override public boolean onSingleTapConfirmed(MotionEvent event) {
                if (!view.isAttachedToWindow() || view.hasSelection() || view.getLayout() == null) return false;
                Layout layout = view.getLayout();
                float x = event.getX() - view.getTotalPaddingLeft() + view.getScrollX();
                int y = (int) event.getY() - view.getTotalPaddingTop() + view.getScrollY();
                if (y < 0 || y >= layout.getHeight()) return false;
                int line = layout.getLineForVertical(y);
                if (x < layout.getLineLeft(line) || x >= layout.getLineRight(line)) return false;
                int offset = layout.getOffsetForHorizontal(line, x);
                Spannable visible = (Spannable) view.getText();
                ClickableSpan[] hits = visible.getSpans(offset, offset, ClickableSpan.class);
                if (hits.length == 0) return false;
                hits[0].onClick(view);
                return true;
            }
        });
        view.setOnTouchListener((v, event) -> { taps.onTouchEvent(event); return false; });
    }

    private int dp(int value) { return Math.round(value * getResources().getDisplayMetrics().density); }
}
