import type { AppViewDecision, PendingAppView } from "../generated/bindings";
import { call } from "./host";

/** Lists core-owned optional app capture requests; reading never captures anything. */
export function pendingAppViews(): Promise<PendingAppView[]> {
  return call("pending_app_views");
}

/** Decides one live request. The core owns grants, cancellation and late-response rejection. */
export function answerAppViewPermission(requestId: string, decision: AppViewDecision): Promise<null> {
  return call("answer_app_view_permission", { request_id: requestId, decision });
}
