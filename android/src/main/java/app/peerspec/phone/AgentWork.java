package app.peerspec.phone;

import java.util.ArrayList;
import java.util.List;
import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

/** One authenticated overview. A question may outlive the run that asked it. */
record AgentWork(List<Item> items, boolean truncated) {
    record Item(String spec, String specification, String discussion, String title, String state) {}

    static AgentWork read(JSONObject data) throws JSONException {
        JSONArray rows = data.getJSONArray("items");
        List<Item> items = new ArrayList<>(rows.length());
        for (int i = 0; i < rows.length(); i++) {
            JSONObject row = rows.getJSONObject(i);
            String phase = row.isNull("phase") ? "" : row.getString("phase");
            boolean stopping = row.has("stop_requested") && row.getBoolean("stop_requested");
            String state = stopping ? "Stopping…" : phaseLabel(phase);
            if (!row.isNull("question_run_id")) {
                boolean current = row.getString("question_run_id").equals(row.opt("run_id"));
                String question = current ? "Question for you" : "Question from an earlier run";
                if (current && phase.equals("waiting_for_answer") && !stopping) state = "";
                state = state.isEmpty() ? question : question + " · " + state;
            }
            if (state.isEmpty()) throw new JSONException("Unknown agent status. Refresh active work.");
            if (!row.isNull("provider")) state += " · " + row.getString("provider");
            items.add(new Item(row.getString("spec"), row.getString("spec_title"), row.getString("id"),
                    row.getString("title"), state));
        }
        return new AgentWork(items, data.getBoolean("truncated"));
    }

    static String phaseLabel(String phase) {
        return switch (phase) {
            case "queued" -> "Queued";
            case "preparing" -> "Preparing…";
            case "running" -> "Working…";
            case "applying" -> "Applying changes…";
            case "retrying" -> "Retrying…";
            case "failed" -> "Agent failed · See run details on your computer";
            case "stopped" -> "Agent stopped";
            case "interrupted" -> "Agent interrupted";
            case "waiting_for_approval" -> "Review your agent’s request on your PC";
            case "waiting_for_answer" -> "Answer your agent’s question on your PC";
            default -> "";
        };
    }
}
