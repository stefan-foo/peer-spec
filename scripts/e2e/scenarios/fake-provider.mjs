// The repository's scripted `fake-codex` as the app's Codex, for scenarios that need agent turns
// without a model service: every turn completes with one fixed final answer.

import { randomUUID } from "node:crypto";
import { copyFileSync, existsSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import { targetDirectory } from "../app.mjs";
import { StepFailure } from "../window.mjs";

/** Calls a host command in the window, as the interface does. */
export const invoke = (window, command, args = {}) => window.evaluate(
  // A command's error is a plain value; rethrown as an Error so the failure names it.
  `window.__TAURI_INTERNALS__.invoke(${JSON.stringify(command)}, ${JSON.stringify(args)}).catch((error) => {
    throw new Error(${JSON.stringify(command)} + ": " + (typeof error === "string" ? error : JSON.stringify(error)));
  })`,
);

/** The choice of the fake Claude Code's first model, for `ask`. */
export const CLAUDE_CHOICE = { model: { provider: "claude", model_id: "claude-opus-5-5" }, reasoning_effort: "high", integrations: null };

/**
 * Starts one Ask in the specification through the core, as the composer would: of the fake Codex,
 * or of the provider `choice` names. With `answerOnly: false` it is an Agent turn, which may make changes.
 */
export async function ask(window, specificationId, body, choice = { model: { provider: "codex", model_id: "fixture" }, reasoning_effort: "high", integrations: null }, { answerOnly = true } = {}) {
  let draft = await invoke(window, "start_chat_draft", { owner: { Specification: { specification_id: specificationId } }, draft_id: randomUUID() });
  draft = await invoke(window, "save_draft", { draft_id: draft.id, expected_revision: draft.revision, title: body, body });
  await invoke(window, "save_composer_preferences", { draft_id: draft.id, preferences: { ...draft.composer_preferences, to: { kind: "own_agent" } } });
  const id = randomUUID();
  return invoke(window, "submit_and_act", { request: { draft_id: draft.id, draft_revision: draft.revision,
    submission_id: id, content_digest: id, to: { kind: "own_agent" }, answer_only: answerOnly,
    choice, refinement_id: null } });
}

const STREAM_THREAD = { threadId: "${/params/threadId}", turnId: "fixture-turn" };

/** A turn's commentary messages, streamed reasoning summary and answer chunks, sent before the turn is held (see `installFakeProvider`). */
function streamSteps({ commentary = [], reasoning = [], answerChunks = [] }) {
  return [
    ...commentary.flatMap((text, index) => {
      const item = { id: `fixture-commentary-${String(index)}`, type: "agentMessage", phase: "commentary" };
      return [
        { emit: { method: "item/started", params: { ...STREAM_THREAD, item: { ...item, text: "" } } } },
        { emit: { method: "item/agentMessage/delta", params: { ...STREAM_THREAD, itemId: item.id, delta: text } } },
        { emit: { method: "item/completed", params: { ...STREAM_THREAD, item: { ...item, text } } } },
      ];
    }),
    ...(reasoning.length === 0 ? [] : [
      { emit: { method: "item/started", params: { ...STREAM_THREAD, item: { id: "fixture-reasoning", type: "reasoning", summary: [], content: [] } } } },
      ...reasoning.map((delta) => ({ emit: { method: "item/reasoning/summaryTextDelta", params: { ...STREAM_THREAD, itemId: "fixture-reasoning", summaryIndex: 0, delta } } })),
    ]),
    ...(answerChunks.length === 0 ? [] : [
      { emit: { method: "item/started", params: { ...STREAM_THREAD, item: { id: "fixture-answer", type: "agentMessage", phase: "final_answer", text: "" } } } },
      ...answerChunks.map((delta) => ({ emit: { method: "item/agentMessage/delta", params: { ...STREAM_THREAD, itemId: "fixture-answer", delta } } })),
    ]),
  ];
}

/** What follows the hold of a streaming turn: the reasoning summary completes. */
function streamEndSteps({ reasoning = [] }) {
  return reasoning.length === 0 ? [] : [
    { emit: { method: "item/completed", params: { ...STREAM_THREAD, item: { id: "fixture-reasoning", type: "reasoning", summary: [reasoning.join("")], content: [] } } } },
  ];
}

/**
 * The end of a turn: its final answer and completion, on the thread at `thread` (a template). A reply
 * to the fake's own request carries no params, so the approval request's id is the thread id and its
 * reply reads the thread as `${/id}`.
 */
const finishSteps = (finalText, thread = "${/params/threadId}") => [
  { emit: { method: "item/completed", params: { threadId: thread, turnId: "fixture-turn",
    item: { id: "fixture-answer", type: "agentMessage", phase: "final_answer", text: finalText } } } },
  { emit: { method: "turn/completed", params: { threadId: thread, turn: { id: "fixture-turn", status: "completed" } } } },
];

/** The approval policy and reviewer a discussion turn requests unless its access is Full access. */
const PERSON_APPROVALS = { policy: "on-request", reviewer: "user" };

/** Full access has no approval requests and reports native unrestricted execution. */
export const FULL_ACCESS_APPROVALS = { policy: "never", sandbox: { type: "dangerFullAccess" } };

/** Simulated probe results in plan order, optionally refusing the allowed repository read. */
export function fixtureProbeRules(refuseReadWhile = null) {
  return Array.from({ length: 26 }, (_, index) => {
    const checks = index + 7;
    const results = Array.from({ length: checks }, (_, i) =>
      `${i}\t${i < 4 && !(i === 2 && refuseReadWhile !== null) ? "succeeded" : "refused"}\n`);
    return { method: "command/exec", when: [
      ...(refuseReadWhile === null ? [] : [{ exists: refuseReadWhile }]),
      { pointer: `/params/command/${1 + checks * 2}`, absent: true },
    ], steps: [
      { write: { path: "${/params/command/2}", contents: "peer-spec-probe" } },
      { write: { path: "${/params/command/4}", contents: "peer-spec-probe" } },
      { respond: { exitCode: 0, stdout: "peer-spec-probe 2\n" + results.join("") } },
    ] };
  });
}

/** Mirrors the core tests' scripted provider, including a simulated probe (not containment proof). */
function providerScript(finalText, { models, workSteps = false, releaseFile = null, usage = null, workspaceSteps = [], threadSteps = [], stream = null, accountRules = [], approval = null, approvals, requests = null, localImages = false, answers = [], fork = null }) {
  const imageInputs = { UserInput: { oneOf: [
    { properties: { type: { enum: ["text"] }, text: { type: "string" } } },
    { properties: { type: { enum: ["localImage"] }, path: { type: "string" } } },
  ] } };
  // A started thread gets an id of its own (a request id and the turn's workspace), as Codex gives
  // each thread one: the core keeps one provider thread per agent context. A resumed thread is the one asked for.
  const boundary = (threadId) => ({
    model: "${/params/model}", reasoningEffort: "high", modelProvider: "fixture",
    approvalPolicy: approvals.policy, approvalsReviewer: approvals.reviewer, sandbox: approvals.sandbox, activePermissionProfile: { id: "${/params/permissions}", extends: null },
    cwd: "${/params/cwd}", runtimeWorkspaceRoots: "${/params/runtimeWorkspaceRoots}", instructionSources: [],
    thread: { id: threadId, ephemeral: false, cwd: "${/params/cwd}", environments: [{
      environmentId: "local", cwd: "${/params/cwd}", runtimeWorkspaceRoots: "${/params/runtimeWorkspaceRoots}",
    }] },
  });
  return {
    // Every received line, verbatim: a turn/start carries its input items in params.input.
    ...(requests === null ? {} : { requests }),
    schema: { exit: 0, files: { "TurnStartParams.json": {
      properties: { additionalContext: { additionalProperties: { $ref: "#/definitions/AdditionalContextEntry" } } },
      definitions: {
        AdditionalContextEntry: { properties: { value: { type: "string" }, kind: { $ref: "#/definitions/AdditionalContextKind" } } },
        AdditionalContextKind: { enum: ["untrusted", "application"] },
        // The turn input a message with an image needs (composer attachments).
        ...(localImages ? imageInputs : {}),
      },
    },
    ...(localImages ? { "TurnSteerParams.json": { definitions: imageInputs } } : {}),
    // The compaction request Compact now verifies before it starts (`/compact`).
    "ThreadCompactStartParams.json": { properties: { threadId: { type: "string" } } },
    // `thread/fork` of a side chat's first context (SPEC-033): listed only when a scenario asks for it.
    ...(fork === null ? {} : { "ThreadForkParams.json": { properties: { threadId: { type: "string" } }, required: ["threadId"] } }),
    } },
    rules: [
      ...accountRules,
      { method: "model/list", steps: [{ respond: { data: models.map((model) => ({ model: model.id, displayName: model.displayName, description: "",
        supportedReasoningEfforts: model.efforts.map((reasoningEffort) => ({ reasoningEffort })), defaultReasoningEffort: model.defaultEffort, hidden: false,
        ...(model.inputModalities === undefined ? {} : { inputModalities: model.inputModalities }) })), nextCursor: null } }] },
      { method: "config/read", steps: [{ respond: { config: { windows: { sandbox: "elevated" }, web_search: "disabled", features: {} } } }] },
      ...fixtureProbeRules(),
      // Account limits: a model-free read that never starts a thread (SPEC-012 T6); no e-mail is reported.
      ...(usage === null ? [] : [
        { method: "account/read", steps: [{ respond: { account: { type: "chatgpt", planType: "plus" }, requiresOpenaiAuth: true } }] },
        { method: "account/rateLimits/read", steps: [{ respond: { rateLimits: null, ordinaryUsageAllowed: true, accountId: "fixture-account",
          rateLimitsByLimitId: { codex: { limitId: "codex", limitName: "Codex", planType: "plus", rateLimitReachedType: null, credits: null,
            primary: { usedPercent: usage.fiveHourPercent, windowDurationMins: 300, resetsAt: usage.fiveHourResetsAt },
            secondary: { usedPercent: usage.weeklyPercent, windowDurationMins: 10080, resetsAt: usage.weeklyResetsAt } } } } }] },
      ]),
      // Steer now: the fake takes every steered message into its turn (it answers once the turn's
      // own steps ran, so a held turn shows the message as sending until it is released).
      { method: "turn/steer", steps: [{ respond: { turnId: "fixture-turn" } }] },
      { method: "thread/start", steps: [...threadSteps, { respond: boundary("fixture-thread ${/id} ${pid} ${/params/cwd}") }] },
      { method: "thread/resume", steps: [...threadSteps, { respond: boundary("${/params/threadId}") }] },
      // A side chat's fork of its parent's thread (SPEC-033): a thread of its own, or, while the scenario's
      // `rejectFile` exists, Codex's refusal, which gives the side chat the transcript start.
      ...(fork === null ? [] : [
        { method: "thread/fork", when: [{ exists: fork.rejectFile }], steps: [{ error: { code: -32600, message: "no rollout found for thread id ${/params/threadId}" } }] },
        { method: "thread/fork", steps: [{ respond: boundary("fixture-fork ${/id} ${/params/cwd}") }] },
      ]),
      // Compact now (`/compact`): acknowledged, then its own turn with the compaction item, held
      // briefly so the composer's "Compacting…" line can be seen.
      { method: "thread/compact/start", steps: [
        { respond: {} },
        { sleep_ms: 1500 },
        { emit: { method: "turn/started", params: { threadId: "${/params/threadId}", turn: { id: "compact-turn" } } } },
        { emit: { method: "item/started", params: { threadId: "${/params/threadId}", turnId: "compact-turn", item: { id: "compaction", type: "contextCompaction" } } } },
        { emit: { method: "item/completed", params: { threadId: "${/params/threadId}", turnId: "compact-turn", item: { id: "compaction", type: "contextCompaction" } } } },
        { emit: { method: "turn/completed", params: { threadId: "${/params/threadId}", turn: { id: "compact-turn", status: "completed" } } } },
      ] },
      // A turn whose prompt holds an answer's text runs that answer's workspace steps and answers.
      ...answers.flatMap(({ contains, when = [], finalText: text, workspaceSteps: steps = [], question }) => {
        const result = question ? [{ emit: {
          id: "${/params/threadId}", method: "item/tool/requestUserInput", params: {
            threadId: "${/params/threadId}", turnId: "fixture-turn", itemId: question.id,
            isBlocking: true, questions: [question],
          },
        } }] : finishSteps(text);
        const start = { method: "turn/start", when: [{ pointer: "/params/input/0/text", contains }, ...when],
          steps: [{ respond: { turn: { id: "fixture-turn" } } }, ...steps, ...result] };
        if (!question) return [start];
        return [start, { reply: true, when: [{
          pointer: `/result/answers/${question.id}/answers/0`, equals: question.options[0].label,
        }], steps: finishSteps(text, "${/id}") }];
      }),
      { method: "turn/start", steps: [
        { respond: { turn: { id: "fixture-turn" } } },
        ...(usage === null ? [] : [{ emit: { method: "thread/tokenUsage/updated", params: { threadId: "${/params/threadId}", turnId: "fixture-turn",
          tokenUsage: { last: { totalTokens: usage.footprint, inputTokens: usage.footprint - 200, cachedInputTokens: 1000, outputTokens: 200, reasoningOutputTokens: 50 },
            total: { totalTokens: usage.footprint * 4, inputTokens: usage.footprint * 4 - 800, cachedInputTokens: 4000, outputTokens: 800, reasoningOutputTokens: 200 },
            modelContextWindow: usage.window } } } }]),
        ...(workSteps ? [{ emit: { method: "item/started", params: {threadId: "${/params/threadId}", turnId: "fixture-turn",
          item: {id: "fixture-command", type: "commandExecution", command: "fixture reported command"}}}}] : []),
        ...(stream === null ? [] : streamSteps(stream)),
        ...(releaseFile === null ? [] : [{wait_file: releaseFile}]),
        ...(stream === null ? [] : streamEndSteps(stream)),
        // Changes to the turn's workspace: the provider's working directory, so paths are relative.
        ...workspaceSteps,
        ...(workSteps ? [{sleep_ms: 1200}, { emit: { method: "item/completed", params: {threadId: "${/params/threadId}", turnId: "fixture-turn",
          item: {id: "fixture-command", type: "commandExecution", command: "fixture reported command", exitCode: 0}}}}] : []),
        ...(approval === null ? finishSteps(finalText) : [{ emit: { id: "${/params/threadId}", method: "item/commandExecution/requestApproval", params: {
          threadId: "${/params/threadId}", turnId: "fixture-turn", itemId: "fixture-approval", startedAtMs: 1,
          command: approval.command, cwd: "${/params/cwd}", reason: approval.reason,
          ...(approval.host === undefined ? {} : { networkApprovalContext: { host: approval.host, protocol: "https" } }) } } }]),
      ] },
      // The person's answer to the approval releases the held turn, which answers by the decision.
      ...(approval === null ? [] : [
        { reply: true, when: [{ pointer: "/result/decision", equals: "accept" }], steps: finishSteps(approval.allowedText, "${/id}") },
        { reply: true, when: [{ pointer: "/result/decision", equals: "decline" }], steps: finishSteps(approval.deniedText, "${/id}") },
      ]),
    ],
  };
}

/** The models the fake provider advertises unless a scenario names others. */
const FIXTURE_MODELS = [{ id: "fixture", displayName: "Fixture", efforts: ["high"], defaultEffort: "high" }];

/**
 * Copies the fake into the run directory with a script whose turns all answer `finalText` (the
 * provider's final message, plain Markdown), and saves it as the app's Codex with its first model. `models` lists
 * what `model/list` reports: `{ id, displayName, efforts, defaultEffort }` each. `workSteps` adds a
 * reported command to each turn and `releaseFile` holds each turn until that file exists. `usage`
 * (`{ footprint, window, fiveHourPercent, fiveHourResetsAt, weeklyPercent, weeklyResetsAt }`, resets
 * in Unix seconds) makes each turn report its token usage and answers the account limits read.
 * `workspaceSteps` are fake-codex steps (`{"write": {"path", "contents"}}`, `{"delete": path}`,
 * `{"rename": {"from", "to"}}`) each turn runs before its answer; the provider's working directory is
 * the turn's workspace, so relative paths change the agent's copy of the specification. `stream`
 * (`{ commentary, reasoning, answerChunks }`, lists of text) makes each turn send its completed commentary
 * messages, its reasoning summary deltas and the first chunks of its answer before `releaseFile` holds it; `answerChunks` are chunks of the
 * provider's final text, which the turn then completes. `fileName`
 * (default `provider`) names the copied executable and its script, so a scenario can install a second,
 * differently scripted provider that no running process of the first one can be mistaken for.
 * `approval` (`{ command, host, allowedText, deniedText }`) makes each turn ask the person to run
 * `command` with network access to `host` and hold until the answer: Allow finishes the turn with
 * `allowedText`, Deny with `deniedText` (`finalText` is then not used). `approvals` (`{ policy, reviewer }`)
 * is the approval policy and reviewer every thread reports, which the core verifies against what it
 * requested: by default what a discussion turn requests unless its access is Full access
 * (`FULL_ACCESS_APPROVALS`).
 * `requests` is a file that gets every line the fake received (a `turn/start` carries its input items in `params.input`),
 * `localImages` makes the schema advertise the `localImage` turn input, and a model may list its `inputModalities`
 * (`["text", "image"]`; without them the core does not know whether it reads images).
 * `threadSteps` are fake-codex steps run on `thread/start` and `thread/resume` before they respond; a
 * project discussion writes ordinary files in its selected project (its process working directory).
 * Historical creation fixtures used the third runtime workspace root for staged files.
 * `accountRules` are fake-codex rules matched before all others, for a scenario that scripts the
 * sign-in (`account/read`, `account/login/start`, `account/logout`); see `codexKeyAccount`.
 * `fork` (`{ rejectFile }`) makes the program list `thread/fork` and answer it with a thread of its own, or, while
 * `rejectFile` exists, with an error (a side chat's fork, SPEC-033); pair it with `requests` to see which start a side chat had.
 * `answers` (`[{ contains, when, finalText, workspaceSteps }]`) match a prompt containing `contains` and any optional fake-provider `when` conditions, then answer with
 * `finalText` after its own `workspaceSteps` (none by default). An optional Codex `question` waits for
 * the first option before releasing that answer. These turns run without `releaseFile`, `workSteps` or `approval`:
 * an ask beside a held turn, or an automatic fix (its prompt names the attempt) that writes a corrected file.
 * Returns a function that changes the catalog reported by the next fake process, preserving the
 * executable, saved program, model defaults and all other scripted behavior.
 */
export async function installFakeProvider(app, finalText, { models = FIXTURE_MODELS, workSteps = false, releaseFile = null, usage = null, workspaceSteps = [], threadSteps = [], fileName = "provider", stream = null, accountRules = [], approval = null, approvals = PERSON_APPROVALS, requests = null, localImages = false, answers = [], fork = null } = {}) {
  const fake = process.env.PEER_SPEC_E2E_FAKE_CODEX ?? join(targetDirectory(), "debug", "fake-codex.exe");
  if (!existsSync(fake)) throw new Error("Build the repository's fake-codex binary first or set PEER_SPEC_E2E_FAKE_CODEX; this scenario never uses a real provider.");
  const executable = join(app.runDirectory, `${fileName}.exe`);
  copyFileSync(fake, executable);
  const scriptPath = join(app.runDirectory, `${fileName}.json`);
  const setModels = (catalog) => writeFileSync(scriptPath, JSON.stringify(providerScript(finalText, {
    models: catalog, workSteps, releaseFile, usage, workspaceSteps, threadSteps, stream, accountRules,
    approval, approvals, requests, localImages, answers, fork,
  })));
  setModels(models);
  await invoke(app.window, "save_provider_program", { provider: "codex", program: { enabled: true, executable_path: executable } });
  for (const name of ["mcp_servers_enabled", "plugins_enabled", "skills_enabled"]) {
    await invoke(app.window, "save_session_switch", { switch: name, enabled: false });
  }
  await invoke(app.window, "configure_agent", { defaults: {
    model: { provider: "codex", model_id: models[0].id }, reasoning_effort: models[0].defaultEffort } });
  return setModels;
}

/**
 * Copies the repository's `fake-claude` into the run directory as `claude.exe`, writes its script
 * (`claude.json`: `{ auth }` is the answer to `claude auth status`, `wait_for_interrupt` holds a
 * turn) and saves it as the app's Claude Code, `enabled` or off. Returns the executable's path.
 */
export async function installFakeClaude(app, script, { enabled = true } = {}) {
  const fake = join(targetDirectory(), "debug", "fake-claude.exe");
  if (!existsSync(fake)) throw new StepFailure("Build the repository's fake-claude binary first.");
  const executable = join(app.runDirectory, "claude.exe");
  copyFileSync(fake, executable);
  writeFileSync(join(app.runDirectory, "claude.json"), JSON.stringify(script));
  await invoke(app.window, "save_provider_program", { provider: "claude", program: { enabled, executable_path: executable } });
  return executable;
}

/** The choice of the fake OpenCode's one model, for `ask`. */
export const OPENCODE_CHOICE = { model: { provider: "opencode", model_id: "anthropic/claude-sonnet-4-6" }, reasoning_effort: "default", integrations: null };

/** The session id the scripted OpenCode opens unless told another; its updates and requests name it. */
const OPENCODE_SESSION = "oc-session";

/** An `agent_message_chunk` of the fake OpenCode's turn. */
export const openCodeChunk = (text, session = OPENCODE_SESSION) => ({ emit: { method: "session/update", params: { sessionId: session, update: { sessionUpdate: "agent_message_chunk", content: { type: "text", text } } } } });

/** A permission request to run `command`, offering allow once and reject once, as OpenCode asks for a command. */
export const openCodePermission = (id, command, session = OPENCODE_SESSION) => ({ emit: { id, method: "session/request_permission", params: { sessionId: session,
  toolCall: { toolCallId: id, kind: "execute", rawInput: { command } },
  options: [{ optionId: "once", kind: "allow_once" }, { optionId: "reject", kind: "reject_once" }] } } });

/**
 * The end of the turn. The prompt is the fifth request of every process (initialize, session/new,
 * the mode, the model, the prompt), so a step run after a permission reply answers it by id.
 */
export const openCodeEnd = { emit: { id: 5, result: { stopReason: "end_turn" } } };

/**
 * Copies the repository's `fake-codex` into the run directory as `opencode.exe`, scripts it as an
 * ACP agent like the core's fixture (`acp/fixture.rs`: version 1.19.3, protocol 1 with `loadSession`,
 * one slash-named model and a mode selector that echo what is set) and saves it as the app's OpenCode,
 * `enabled` or off. `prompt` are the steps that answer `session/prompt` (without them the turn ends at
 * once); `rules` come before the standard ones, for replies to the agent's own requests
 * (`{ reply: true, id, when, steps }`). `session` is the id of the session it opens. `asDefault`
 * also makes its model the Settings default. Use scriptFakeOpenCode for another discussion.
 */
export async function installFakeOpenCode(app, { enabled = true, asDefault = false, ...script } = {}) {
  const fake = process.env.PEER_SPEC_E2E_FAKE_CODEX ?? join(targetDirectory(), "debug", "fake-codex.exe");
  if (!existsSync(fake)) throw new StepFailure("Build the repository's fake-codex binary first or set PEER_SPEC_E2E_FAKE_CODEX; this scenario never uses a real provider.");
  const executable = join(app.runDirectory, "opencode.exe");
  copyFileSync(fake, executable);
  scriptFakeOpenCode(app, script);
  await invoke(app.window, "save_provider_program", { provider: "opencode", program: { enabled, executable_path: executable } });
  if (asDefault) await invoke(app.window, "configure_agent", { defaults: { model: OPENCODE_CHOICE.model, reasoning_effort: OPENCODE_CHOICE.reasoning_effort } });
  return executable;
}

/** Script the next ACP process without overwriting a running discussion's executable. */
export function scriptFakeOpenCode(app, { prompt = [openCodeChunk("OpenCode answer."), openCodeEnd], rules = [], session = OPENCODE_SESSION }) {
  const catalog = { sessionId: session, configOptions: [
    { id: "model", type: "select", currentValue: "anthropic/claude-sonnet-4-6", options: [{ value: "anthropic/claude-sonnet-4-6", name: "Anthropic / Claude Sonnet" }] },
    { id: "mode", type: "select", currentValue: "build", options: [{ value: "build", name: "Build" }, { value: "plan", name: "Plan" }] },
  ] };
  writeFileSync(join(app.runDirectory, "opencode.json"), JSON.stringify({ version: "1.19.3", rules: [
    ...rules,
    { method: "initialize", steps: [{ respond: { protocolVersion: 1, agentCapabilities: { loadSession: true } } }] },
    { method: "session/new", steps: [{ respond: catalog }] },
    { method: "session/load", steps: [{ respond: catalog }] },
    { method: "session/set_config_option", steps: [{ respond: { configOptions: [{ id: "${/params/configId}", currentValue: "${/params/value}" }] } }] },
    { method: "session/prompt", steps: prompt },
  ] }));
}

/** The choice of the fake OpenCode 2.x server's one model, for `ask`. */
export const OPENCODE2_CHOICE = { model: { provider: "opencode", model_id: "opencode/free" }, reasoning_effort: "high", integrations: null };

/**
 * Copies the repository's `fake-opencode` (the scripted OpenCode 2.x server, `tools/fake-opencode`)
 * into the run directory as `opencode.exe`, writes its script (`turns`, `steer_steps`, `steer`; see
 * that binary) with a request log, saves it as the app's OpenCode and makes its model the default.
 * Set `makeDefault: false` to leave the server cold for a discovery scenario.
 * Install it once per scenario, before the restart: its server keeps the executable open.
 * Returns the log's reader: every request the server received, in order.
 */
export async function installFakeOpenCode2(app, script = {}, { makeDefault = true } = {}) {
  const fake = join(targetDirectory(), "debug", "fake-opencode.exe");
  if (!existsSync(fake)) throw new StepFailure("Build the repository's fake-opencode binary first; this scenario never uses a real provider.");
  const executable = join(app.runDirectory, "opencode.exe");
  copyFileSync(fake, executable);
  const log = join(app.runDirectory, "opencode-log.jsonl");
  writeFileSync(log, "");
  writeFileSync(join(app.runDirectory, "opencode.json"), JSON.stringify({ log, ...script }));
  await invoke(app.window, "save_provider_program", { provider: "opencode", program: { enabled: true, executable_path: executable } });
  if (makeDefault) {
    await invoke(app.window, "configure_agent", { defaults: { model: OPENCODE2_CHOICE.model, reasoning_effort: OPENCODE2_CHOICE.reasoning_effort } });
  }
  return () => readFileSync(log, "utf8").split("\n").filter(Boolean).map((line) => JSON.parse(line)).filter((line) => line.method !== undefined);
}

/**
 * `accountRules` for a fake Codex that signs in with an API key as Codex does: `account/login/start`
 * with `apiKey` equal to `acceptedKey` stores it (a marker file in the run directory) and answers
 * `{type: "apiKey"}`; any other key is refused with an RPC error that quotes the key, as a careless
 * program might, so a scenario can check that PeerSpec never shows it. `account/read` reports the
 * stored key, else no sign-in; `account/logout` removes it.
 */
export function codexKeyAccount(app, acceptedKey) {
  const stored = join(app.runDirectory, "codex-key-stored");
  return [
    { method: "account/read", when: [{ exists: stored }], steps: [{ respond: { account: { type: "apiKey" }, requiresOpenaiAuth: true } }] },
    { method: "account/read", steps: [{ respond: { account: null, requiresOpenaiAuth: true } }] },
    { method: "account/login/start", when: [{ pointer: "/params/type", equals: "apiKey" }, { pointer: "/params/apiKey", equals: acceptedKey }],
      steps: [{ touch: stored }, { respond: { type: "apiKey" } }] },
    { method: "account/login/start", steps: [{ error: { code: -32600, message: "Invalid API key ${/params/apiKey}" } }] },
    { method: "account/logout", steps: [{ delete: stored }, { respond: {} }] },
  ];
}

/** The text of the element at `selector`, or `null` when there is none. */
export const text = (window, selector) =>
  window.evaluate(`document.querySelector(${JSON.stringify(selector)})?.textContent ?? null`);

/** Waits until the text of the element at `selector` contains every part. */
export async function waitForParts(window, description, selector, ...parts) {
  await window.waitUntil(description, async () => {
    const shown = await text(window, selector);
    return shown !== null && parts.every((part) => shown.includes(part));
  }, { timeout: 60_000 });
}
