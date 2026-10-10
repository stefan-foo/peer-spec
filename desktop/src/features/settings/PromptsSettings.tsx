import { type ReactElement, useCallback, useEffect, useMemo, useRef, useState } from "react";

import { useSettingsRevision } from "../../app/useSettingsChanged";
import { Button, InfoButton, InlineNotice, SegmentedControl } from "../../components";
import type { AgentPromptSettings, PromptRefinementSettings } from "../../generated/bindings";
import { locateSkillMentions } from "../../ipc/composer";
import { describeFailure, hasHost } from "../../ipc/host";
import {
  agentPromptSettings,
  discoverRefinementSkills,
  previewAgentPrompt,
  promptRefinementSettings,
  saveAgentPromptTemplates,
  savePromptRefinementSettings,
} from "../../ipc/prompts";
import { type Projection, emptyProjection, projectBody, sourceOf } from "../composer/mentionProjection";
import { SkillInput } from "../composer/SkillInput";
import { DraftFooter } from "./DraftFooter";
import { useDraft, useDraftState } from "./drafts";
import {
  type PromptAction,
  promptActions,
  refinementToSave,
  sampleComment,
  templatesEqual,
  withTemplate,
} from "./prompts";
import { SettingsPage } from "./SettingsPage";

import "./PromptsSettings.css";

const commentPromptsInfo =
  "Customize the wording sent with a selected comment. Include {{comment}} exactly once. Optional variables are {{repository_path}} and {{specification_path}}. Unknown or incomplete variables are rejected. Permissions, supporting context and response rules remain application-owned.";

const refinerInfo =
  "Type $ to select skills. Use {{comment}} to place the draft, or leave it out to append the draft once at the end. Project skills must be available in the discussion being refined. These settings apply to every discussion.";

/** The skills the refiner's instructions can mention: the personal ones, as no specification is open here. */
const personalSkills = (operationId: string) => discoverRefinementSkills(operationId, null);

const sameInstructions = (a: Projection, b: Projection): boolean => sourceOf(a) === sourceOf(b);

/**
 * The Prompts page: the wording of the comment actions, and the instructions of the prompt
 * refiner. Both are text drafts: edits stay in the draft until the footer's Save writes them, one
 * footer for the page, and the page registers its drafts with the dialog (Settings keeps the page
 * mounted while they are unsaved and asks before closing). Everything is read and saved locally,
 * so the page works without Codex; only the `$` skill suggestions start the provider's metadata
 * discovery, and only when a `$` is typed. The refiner's model is chosen on the Agent page; its
 * instructions cannot be saved until one is set.
 */
export function PromptsSettings(): ReactElement {
  const [action, setAction] = useState<PromptAction>("ask");
  const [defaults, setDefaults] = useState<AgentPromptSettings | null>(null);
  // The model saved with the instructions (`null` until one is chosen); `undefined` until read.
  const [refinerModel, setRefinerModel] = useState<PromptRefinementSettings["model"] | undefined>(undefined);
  const [loadFailure, setLoadFailure] = useState<string | null>(null);
  const [retries, setRetries] = useState(0);
  // Another window saved the templates or the refiner: only the stored values change; a draft stays.
  const settingsRevision = useSettingsRevision("Prompts", "PromptRefinement");
  const [preview, setPreview] = useState<{ text: string } | null>(null);
  const [previewFailure, setPreviewFailure] = useState<string | null>(null);
  const [previewing, setPreviewing] = useState(false);
  const [skillFailure, setSkillFailure] = useState<string | null>(null);

  const comment = useDraftState<AgentPromptSettings["templates"]>(async (templates) => {
    await saveAgentPromptTemplates(templates);
  }, templatesEqual);
  const refiner = useDraftState<Projection>(async (instructions) => {
    // The core saves instructions and model as one value; the model is read just before saving.
    const current = await promptRefinementSettings();
    setRefinerModel(current.model);
    await savePromptRefinementSettings(refinementToSave(current, sourceOf(instructions)));
  }, sameInstructions);
  const loadComment = comment.load;
  const loadRefiner = refiner.load;
  const editComment = comment.edit;
  const editRefiner = refiner.edit;
  const revertComment = comment.revert;
  const revertRefiner = refiner.revert;
  const saveComment = comment.save;
  const saveRefiner = refiner.save;

  useEffect(() => {
    if (!hasHost()) return;
    let current = true;
    Promise.all([agentPromptSettings(), promptRefinementSettings()])
      .then(async ([prompts, refinement]) => {
        let located: Awaited<ReturnType<typeof locateSkillMentions>> = [];
        let failure: string | null = null;
        if (refinement.instructions.trim() !== "") {
          try {
            located = await locateSkillMentions(refinement.instructions);
          } catch (error: unknown) {
            failure = `The skill selections in the instructions could not be read: ${describeFailure(error)} They are shown as text.`;
          }
        }
        if (!current) return;
        setLoadFailure(null);
        setDefaults(prompts);
        loadComment(prompts.templates);
        loadRefiner(projectBody(refinement.instructions, located));
        setRefinerModel(refinement.model);
        setSkillFailure(failure);
      })
      .catch((error: unknown) => {
        if (current) setLoadFailure(describeFailure(error));
      });
    return () => {
      current = false;
    };
  }, [settingsRevision, retries, loadComment, loadRefiner]);

  // The refiner's text input reads the latest text within the event that changed it.
  const latestInstructions = useRef<Projection>(emptyProjection);
  useEffect(() => {
    latestInstructions.current = refiner.value ?? emptyProjection;
  }, [refiner.value]);
  const instructionsEditor = useMemo(
    () => ({
      getProjection: () => latestInstructions.current,
      setProjection: (projection: Projection) => {
        latestInstructions.current = projection;
        editRefiner(projection);
        return true;
      },
    }),
    [editRefiner],
  );

  const dirty = comment.dirty || refiner.dirty;
  const saving = comment.saving || refiner.saving;
  const failure = comment.failure ?? refiner.failure;

  const revert = useCallback((): void => {
    revertComment();
    revertRefiner();
    setPreview(null);
    setPreviewFailure(null);
  }, [revertComment, revertRefiner]);

  /** Saves what changed; the comment prompts first, and nothing is reported saved that was not. */
  const save = useCallback(async (): Promise<boolean> => {
    return (await saveComment()) && (await saveRefiner());
  }, [saveComment, saveRefiner]);

  useDraft("prompts", { dirty, save, revert });

  const templates = comment.value;
  const text = templates === null ? "" : templates[action];
  const actionLabel = promptActions.find((entry) => entry.value === action)?.label ?? "";

  const editTemplate = (next: string): void => {
    if (templates === null) return;
    setPreview(null);
    setPreviewFailure(null);
    editComment(withTemplate(templates, action, next));
  };

  const showPreview = (): void => {
    setPreviewing(true);
    setPreviewFailure(null);
    previewAgentPrompt(text, sampleComment).then(
      (rendered) => {
        setPreviewing(false);
        setPreview({ text: rendered });
      },
      (error: unknown) => {
        setPreviewing(false);
        setPreview(null);
        setPreviewFailure(describeFailure(error));
      },
    );
  };

  const modelNote =
    refinerModel === undefined ? null : refinerModel === null ? (
      <InlineNotice severity="warning">
        Choose a model for the prompt refiner under Models on the Agent page. Instructions cannot be saved
        until one is set.
      </InlineNotice>
    ) : (
      <p className="settings-caption">
        Uses {refinerModel.model.model_id} with {refinerModel.reasoning_effort} reasoning. Change it on the
        Agent page.
      </p>
    );

  return (
    <SettingsPage
      title="Prompts"
      footer={
        <DraftFooter
          dirty={dirty}
          saving={saving}
          failure={failure}
          onRevert={revert}
          onSave={() => {
            void save();
          }}
        />
      }
    >
      <div className="settings-heading">
        <h3>Comment prompts</h3>
        <InfoButton
          title="About comment prompts"
          details={
            defaults === null
              ? commentPromptsInfo
              : `${commentPromptsInfo} Configuration file: ${defaults.file_path}`
          }
        />
      </div>
      {loadFailure !== null && (
        <div className="settings-row-notice">
          <InlineNotice>{loadFailure}</InlineNotice>
          <Button
            onClick={() => {
              setRetries((count) => count + 1);
            }}
          >
            Retry
          </Button>
        </div>
      )}
      {templates !== null && defaults !== null && (
        <>
          <SegmentedControl<PromptAction>
            label="Action"
            segments={promptActions}
            value={action}
            disabled={comment.saving}
            onChange={(next) => {
              setAction(next);
              setPreview(null);
              setPreviewFailure(null);
            }}
          />
          <textarea
            className="settings-code-editor"
            aria-label={`${actionLabel} prompt template`}
            spellCheck={false}
            disabled={comment.saving}
            value={text}
            onChange={(event) => {
              editTemplate(event.target.value);
            }}
          />
          <div className="settings-actions">
            <Button
              disabled={comment.saving}
              onClick={() => {
                setPreview(null);
                setPreviewFailure(null);
                editComment(defaults.defaults);
              }}
            >
              Restore all defaults
            </Button>
            <span className="settings-spacer" />
            <Button disabled={comment.saving || previewing} onClick={showPreview}>
              {previewing ? "Rendering…" : "Preview sample"}
            </Button>
          </div>
          {preview !== null && (
            <pre className="settings-preview" role="region" aria-label="Rendered sample prompt" tabIndex={0}>
              {preview.text}
            </pre>
          )}
          {previewFailure !== null && <InlineNotice>{previewFailure}</InlineNotice>}
        </>
      )}
      <hr className="settings-rule" />

      <div className="settings-heading">
        <h3>Prompt refiner</h3>
        <InfoButton title="About refiner instructions" details={refinerInfo} />
      </div>
      {refiner.value !== null && (
        <>
          <SkillInput
            editor={instructionsEditor}
            projection={refiner.value}
            disabled={refiner.saving}
            label="Prompt refiner instructions"
            placeholder=""
            catalog={personalSkills}
            focusRequest={0}
            submitsOnReturn={false}
            onSend={() => undefined}
            onFailure={setSkillFailure}
          />
          {skillFailure !== null && <InlineNotice>{skillFailure}</InlineNotice>}
          {modelNote}
        </>
      )}
    </SettingsPage>
  );
}
