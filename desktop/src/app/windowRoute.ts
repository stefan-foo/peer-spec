/**
 * What an application window shows, read from its address when it starts. The host opens every
 * window on the same packaged interface and names the content in the address's query: the main
 * window has none, a detached discussion window carries `?discussion=<conversation id>`
 * (`crates/peer-spec-desktop/src/app_windows.rs` writes it; change both together).
 */
export type WindowRoute = { kind: "main" } | { kind: "discussion"; conversationId: string };

/** The query parameter that names the discussion of a detached discussion window. */
const discussionParameter = "discussion";

/** The route of the window whose address has the query string `search` (as `location.search`). */
export function windowRouteFrom(search: string): WindowRoute {
  const conversationId = new URLSearchParams(search).get(discussionParameter);
  return conversationId === null || conversationId === ""
    ? { kind: "main" }
    : { kind: "discussion", conversationId };
}
