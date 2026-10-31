import type { AgentRun, EditingActivity, EditingJob } from "../../generated/bindings";

/** A request of the specification's queue as the core would report it; tests override what they test. */
export function job(id: string, overrides: Partial<EditingJob> = {}): EditingJob {
  const run: AgentRun = {
    run_id: id,
    conversation_id: `chat-${id}`,
    specification_id: "spec",
    captured_message_version: 1,
    context_id: `context-${id}`,
    status: "Queued",
    requested_model: { provider: "codex", model_id: "model" },
    requested_reasoning_effort: "high",
    effective_model: null,
    effective_reasoning_effort: null,
    provisional_text: "",
    error: null,
    question_request: null,
    capture: "Pending",
  };
  return {
    job_id: id,
    conversation_id: `chat-${id}`,
    instruction: `Instruction ${id}`,
    submitted_at: "2026-10-06T10:00:00Z",
    submission_order: 1,
    mode: "SequentialSessions",
    version: 1,
    state: "Queued",
    requires_job_id: null,
    diagnostic: null,
    run,
    proposal_id: null,
    queue_position: null,
    session_position: null,
    needs_attention: false,
    can_run_now: false,
    can_move_earlier: false,
    can_move_later: false,
    can_resume: false,
    can_take_back: true,
    can_revise: false,
    can_retry: false,
    prerequisite_choices: [],
    ...overrides,
  };
}

/** The activity of a specification that runs Sequential sessions with `jobs`. */
export function activity(jobs: EditingJob[], overrides: Partial<EditingActivity> = {}): EditingActivity {
  return {
    specification_id: "spec",
    effective_mode: "SequentialSessions",
    selected_mode: "SequentialSessions",
    generation: 1,
    revision: 1,
    paused: false,
    reason: null,
    pause_reason: null,
    needs_attention: false,
    mode_change_pending: false,
    options: {
      default_mode: "SequentialSessions",
      conflict_policy: "CurrentBehavior",
      fresh_context: false,
      worker_model: null,
      worker_reasoning: null,
    },
    uses_app_default: true,
    automatically_apply_edits: false,
    automatically_apply_edits_override: null,
    jobs,
    blocker: null,
    context_events: [],
    next_context_action: null,
    compact_context: "Available",
    ...overrides,
  };
}
