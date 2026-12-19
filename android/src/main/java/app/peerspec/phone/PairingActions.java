package app.peerspec.phone;

import android.content.Context;
import android.util.AttributeSet;
import android.view.View;
import android.widget.LinearLayout;

/** Centers both pairing actions and stacks them when their full labels exceed the available width. */
public final class PairingActions extends LinearLayout {
    public PairingActions(Context context, AttributeSet attributes) {
        super(context, attributes);
    }

    @Override protected void onMeasure(int widthSpec, int heightSpec) {
        int needed = getPaddingLeft() + getPaddingRight();
        int natural = MeasureSpec.makeMeasureSpec(0, MeasureSpec.UNSPECIFIED);
        for (int i = 0; i < getChildCount(); i++) {
            View action = getChildAt(i);
            if (action.getVisibility() == GONE) continue;
            action.measure(natural, natural);
            LayoutParams params = (LayoutParams) action.getLayoutParams();
            needed += action.getMeasuredWidth() + params.leftMargin + params.rightMargin;
        }
        boolean fits = MeasureSpec.getMode(widthSpec) == MeasureSpec.UNSPECIFIED
                || needed <= MeasureSpec.getSize(widthSpec);
        setOrientation(fits ? HORIZONTAL : VERTICAL);
        super.onMeasure(widthSpec, heightSpec);
    }
}
