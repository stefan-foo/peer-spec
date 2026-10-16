import type {
  AgentActionIntent,
  AgentAnswerDelivery,
  AgentQuestion,
  AgentQuestionRequest,
  AgentRun,
  AgentRunStatus,
  ContainmentProperty,
  Enforcement,
  Integration,
  IntegrationState,
  OperatingSystem,
  ProposalSummary,
  ResidualRisk,
  ToolClass,
} from "../../generated/bindings";

/**
 * The words the interface uses for the core's run states and records (`agent.md` §5,
 * `conversations-review.md` §6, §8). Which state a run is in, what the matrix says and which label
 * is the weakest are the core's answers; this file only names them and decides which of them show
 * a spinner, which are still live, and what a completed result is called.
 */

/** Whether the run's provider turn is in progress (the core's `AgentRunStatus::is_active`). */
export function isActiveStatus(status: AgentRunStatus): boolean {
  switch (status) {
    case "Preparing":
    case "Running":
    case "WaitingForAnswers":
    case "Applying":
      return true;
    case "Completed":
    case "Stopped":
    case "Failed":
    case "Interrupted":
    case "Queued":
      return false;
  }
}

/**
 * Whether a run has a status line of its own. A run that completed, or is working (the work line
 * says so), has nothing to add until the core recorded its containment, which the line
 * opens as Run details; every other state (waiting, failed, stopped, interrupted) is always stated.
 */
export function showsRunLine(status: AgentRunStatus, containmentRecorded: boolean): boolean {
  return containmentRecorded || (status !== "Completed" && status !== "Running");
}

/**
 * What the person can do about their own agent's turn that ended with an error, in the order the
 * failed work line offers it (the renderer message `runFailureAction` names it).
 */
export type RunFailureAction = "retry" | "openSettings" | "dismiss";

const runFailureActions: readonly string[] = [
  "retry",
  "openSettings",
  "dismiss",
] satisfies RunFailureAction[];

export function isRunFailureAction(value: unknown): value is RunFailureAction {
  return typeof value === "string" && runFailureActions.includes(value);
}

/**
 * Whether the core lets the person dismiss a run in `status`: the states that leave the discussion
 * needing them (`ENDED_WITHOUT_RESULT` in the core's `run_summaries`).
 */
export function isDismissibleFailure(status: AgentRunStatus): boolean {
  return status === "Failed" || status === "Interrupted";
}

/**
 * The text the core streams as the provisional answer before the agent wrote any of its own
 * (`providers/codex/output_items.rs`). It describes a turn in progress, so an ended run never shows it
 * as a retained partial answer.
 */
const provisionalPlaceholder = "Preparing response and suggested changes…";

/** Whether `text` is only the core's in-progress placeholder, not anything the agent wrote. */
export function isProvisionalPlaceholder(text: string): boolean {
  return text === provisionalPlaceholder;
}

/** The status line's wording. */
export function statusLabel(status: AgentRunStatus): string {
  switch (status) {
    case "Preparing":
      return "Preparing the agent";
    case "Running":
      return "The agent is working";
    case "WaitingForAnswers":
      return "Waiting for your answer";
    case "Completed":
      return "Completed";
    case "Stopped":
      return "Stopped";
    case "Failed":
      return "Failed";
    case "Interrupted":
      return "Interrupted";
    case "Queued":
      return "Queued";
    case "Applying":
      return "Applying changes";
  }
}

/** The model and reasoning effort the run uses: what the provider reported, else what was requested. */
export function modelAndEffort(run: AgentRun): string {
  const model = run.effective_model ?? run.requested_model;
  const effort = run.effective_reasoning_effort ?? run.requested_reasoning_effort;
  return `${model.model_id} · ${effort}`;
}

/** Where a question's answers went. */
export function deliveryLabel(delivery: AgentAnswerDelivery | null): string | null {
  switch (delivery) {
    case null:
      return null;
    case "Queued":
      return "Answers queued";
    case "Delivered":
      return "Answers delivered";
    case "Uncertain":
      return "Delivery uncertain · answers retained";
    case "Posted":
      return "Answers posted · use Ask agent on the comment to continue";
  }
}

/**
 * The core serializes every question flag, so the optional types come only from its serde
 * defaults, which are its own: a question stored before the flags existed was blocking and
 * allowed a free-form answer, and was not an asynchronous message.
 */
export const isBlockingRequest = (request: AgentQuestionRequest): boolean => request.is_blocking !== false;
export const isAsyncMessageRequest = (request: AgentQuestionRequest): boolean =>
  request.is_async_message === true;
export const allowsOtherAnswer = (question: AgentQuestion): boolean => question.is_other !== false;

/** The question form's title: what answering does to the agent. */
export function questionTitle(request: AgentQuestionRequest, live: boolean): string {
  if (!live) return "Retained question";
  if (isBlockingRequest(request)) return "The agent is waiting for your answer";
  return isAsyncMessageRequest(request) ? "Answer when ready · agent is continuing" : "Answer requested";
}

/** Whether a completed Request edit run ended without a suggestion (the composer says so). */
export function suggestedNothing(
  intent: AgentActionIntent,
  status: AgentRunStatus,
  proposal: ProposalSummary | null,
): boolean {
  return intent === "RequestEdit" && status === "Completed" && proposal === null;
}

// --- enforcement matrix (REQ-053.8, SCN-185) ---------------------------------------------------

/** The label of an enforcement level, as the core's matrix and weakest label name it. */
export function enforcementLabel(enforcement: Enforcement): string {
  switch (enforcement) {
    case "OsEnforced":
      return "OS-enforced";
    case "Partial":
      return "Partial";
    case "ProviderEnforced":
      return "Provider-enforced";
    case "Unverified":
      return "Unverified";
    case "NotSandboxed":
      return "Not sandboxed";
  }
}

/** What a level means, and for a provider-enforced property the residual risk (design §5.2). */
export function enforcementMeaning(enforcement: Enforcement): string {
  switch (enforcement) {
    case "OsEnforced":
      return "An operating system mechanism that Codex configures enforces it.";
    case "Partial":
      return "An operating system mechanism enforces it with a documented gap.";
    case "ProviderEnforced":
      return "Only Codex’s own permission checks or configuration enforce it; the operating system does not. Residual risk: nothing outside Codex stops a mistake or bypass in those checks.";
    case "Unverified":
      return "Not verified on this operating system yet.";
    case "NotSandboxed":
      return "An enabled integration that runs outside the command sandbox.";
  }
}

/** The documented gap of a partial property. */
export function residualRiskText(risk: ResidualRisk): string {
  return residualRiskTexts[risk];
}

const residualRiskTexts: Readonly<Record<ResidualRisk, string>> = {
  LoopbackReachable:
    "Commands cannot reach other computers, but can still reach services listening on this computer’s loopback address (127.0.0.1).",
};

/** Where the documented residual risks are explained. */
export const residualRiskDocument = "Agent file access in docs/features/agent-and-proposals.md";

export function toolClassLabel(toolClass: ToolClass): string {
  switch (toolClass) {
    case "ShellCommands":
      return "Shell commands";
    case "FileTools":
      return "File tools";
    case "Integrations":
      return "Integrations";
  }
}

export function propertyLabel(property: ContainmentProperty): string {
  switch (property) {
    case "DeniedReads":
      return "Denied reads fail";
    case "ScratchOnlyWrites":
      return "Writes only to the run’s scratch folder";
    case "WorkspaceOnlyWrites":
      return "Writes only to the agent’s copy of the specification";
    case "NoNetwork":
      return "No network for commands";
    case "DisabledIntegrations":
      return "Disabled integrations are unavailable";
  }
}

export function integrationLabel(integration: Integration): string {
  switch (integration) {
    case "McpServers":
      return "MCP servers";
    case "Plugins":
      return "Plugins";
    case "Apps":
      return "Apps";
    case "WebSearch":
      return "Web search";
    case "ImageGeneration":
      return "Image generation";
  }
}

export function integrationStateLabel(state: IntegrationState): string {
  switch (state) {
    case "Enabled":
      return "On";
    case "Disabled":
      return "Off";
    case "NotReported":
      return "Not reported (the provider’s default applies)";
  }
}

export function operatingSystemLabel(system: OperatingSystem): string {
  switch (system) {
    case "Macos":
      return "macOS";
    case "Linux":
      return "Linux";
    case "Windows":
      return "Windows";
  }
}
