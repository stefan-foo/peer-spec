package app.peerspec.phone;

import android.view.LayoutInflater;
import android.view.View;
import android.widget.Button;
import android.widget.LinearLayout;
import android.widget.TextView;

/** Renders one attempt to open a saved computer in the activity’s scrollable content area. */
final class ComputerConnectionView {
    private ComputerConnectionView() {}

    static void loading(LinearLayout screen, String computer, Runnable cancel) {
        View prompt = inflate(screen);
        TextView title = prompt.findViewById(R.id.connection_title);
        title.setText(screen.getResources().getString(R.string.connection_opening, computer));
        prompt.findViewById(R.id.connection_progress).setVisibility(View.VISIBLE);
        prompt.findViewById(R.id.connection_leave).setOnClickListener(v -> cancel.run());
        screen.addView(prompt);
    }

    static void failed(LinearLayout screen, String reason, int actionLabel, Runnable action, Runnable backToComputers) {
        View prompt = inflate(screen);
        TextView title = prompt.findViewById(R.id.connection_title);
        title.setText(R.string.connection_failed);
        TextView detail = prompt.findViewById(R.id.connection_reason);
        detail.setText(reason);
        detail.setVisibility(View.VISIBLE);
        Button leave = prompt.findViewById(R.id.connection_leave);
        leave.setText(R.string.connection_back_to_computers);
        leave.setOnClickListener(v -> backToComputers.run());
        Button actionButton = prompt.findViewById(R.id.connection_action);
        actionButton.setText(actionLabel);
        actionButton.setOnClickListener(v -> action.run());
        actionButton.setVisibility(View.VISIBLE);
        screen.addView(prompt);
    }

    private static View inflate(LinearLayout screen) {
        return LayoutInflater.from(screen.getContext()).inflate(R.layout.computer_connection, screen, false);
    }
}
