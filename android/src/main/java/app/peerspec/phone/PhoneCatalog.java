package app.peerspec.phone;

import java.util.ArrayList;
import java.util.List;
import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

/** Ordered, in-memory snapshot of the catalog visible to this phone. */
record PhoneCatalog(List<Group> groups) {
    record Group(String id, String title, List<Specification> specifications) {}
    record Specification(String id, String title) {}

    static PhoneCatalog read(JSONObject data) throws JSONException {
        List<Group> groups = new ArrayList<>();
        JSONArray projects = data.getJSONArray("projects");
        for (int i = 0; i < projects.length(); i++) {
            JSONObject project = projects.getJSONObject(i);
            groups.add(new Group("project:" + project.getString("id"), project.getString("title"),
                    specifications(project.getJSONArray("specifications"))));
        }
        List<Specification> standalone = specifications(data.getJSONArray("standalone_specifications"));
        if (!standalone.isEmpty()) {
            groups.add(new Group("standalone", "Standalone specifications", standalone));
        }
        return new PhoneCatalog(groups);
    }

    private static List<Specification> specifications(JSONArray data) throws JSONException {
        List<Specification> result = new ArrayList<>(data.length());
        for (int i = 0; i < data.length(); i++) {
            JSONObject spec = data.getJSONObject(i);
            result.add(new Specification(spec.getString("id"), spec.getString("title")));
        }
        return result;
    }
}
