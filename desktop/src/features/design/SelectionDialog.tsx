import { type KeyboardEvent, useLayoutEffect, useMemo, useRef, useState } from "react";

import { Icon, IconButton } from "../../components";
import type { SubmitReceipt } from "../../generated/bindings";
import { designComposerState, sendDesignRequest } from "../../ipc/design";
import { Composer } from "../composer/Composer";
import { useComposerRegistry, useComposerSnapshot } from "../composer/ComposerSessions";
import type { DesignSending } from "../composer/composerSession";
import { cancelsOnEscape } from "../composer/escapeCancel";
import { sendAdvice } from "../composer/composerAdvice";
import type { PictureSending } from "./designPictures";
import { type DialogPlacement, dialogMargin, dialogPosition, maximumPlaces, standInReason } from "./designSelection";
import { Starters } from "./Starters";
import { ToolStrip, type ToolStripActions } from "./ToolStrip";
import type { DesignDraftControls } from "./useDesignDraft";
import type { DesignSelection } from "./useDesignSelection";

/**
 * The dialog's width beside its tool strip, and without it (the strip under the composer). Wide
 * enough that the composer's control row shows "To" by name, which it does from 28rem.
 */
const dialogWidth = 700;
const composerWidth = 500;
/** Below this stage width the strip goes under the composer. */
const narrowBelow = 700;

/**
 * The selection dialog (SPEC-024 REQ-179.6, design §24): the comment box of comment anywhere under
 * the selected element. Its quote line names the element and the design (“Button “Pay” · select.html”),
 * its field takes the keyboard on every selection the person made (C1), the To chip, attachments and Send are the composer's own, and
 * Enter sends. The tool strip sits at its side (below it in a narrow design); the starters show
 * while the field is empty. The composer is the unposted inline discussion on the element; with
 * `design` its Send posts the design request: the kept places, the note and this selection as
 * the last place. For your own agent, the model menu holds the request's look-again switch (D14).
 * Escape closes the dialog and keeps unsent words with the element. On an area
 * (REQ-236) the quote line reads “Area · ‹design›”, and the strip has no element actions and the
 * line no parent control.
 */
export function SelectionDialog({
  selection,
  screenLabel,
  specificationId,
  path,
  viewId,
  controls,
  placement,
  onCancel,
  onAnotherPlace,
  onSelectParent,
  onPosted,
  edits,
  pictures,
}: {
  selection: DesignSelection;
  /** The design's name in the quote line. */
  screenLabel: string;
  specificationId: string;
  path: string;
  /** The registered view of the design, whose blocked requests and loaded files go with the request. */
  viewId: string;
  controls: DesignDraftControls;
  placement: DialogPlacement;
  onCancel: () => void;
  onAnotherPlace: () => void;
  /** The ↑ control and `[`: selects the parent of the selected element (REQ-179.1). */
  onSelectParent: () => void;
  onPosted: (receipt: SubmitReceipt) => void;
  /** Style and Text of the tool strip (REQ-180.1, REQ-180.2). */
  edits: Pick<ToolStripActions, "style" | "text">;
  /** Takes the request's pictures as it is sent (REQ-183). */
  pictures: PictureSending;
}) {
  const { place, draft } = selection;
  const registry = useComposerRegistry();
  const session = registry.session(draft);
  const snapshot = useComposerSnapshot(session);
  const root = useRef<HTMLDivElement>(null);
  const [position, setPosition] = useState<{ left: number; top: number } | null>(null);
  const narrow = placement.stage.width < narrowBelow;
  const width = Math.max(0, Math.min(narrow ? composerWidth : dialogWidth, placement.stage.width - 2 * dialogMargin));
  const { anchor, stage, reservedBottom } = placement;

  useLayoutEffect(() => {
    const element = root.current;
    if (element === null) return;
    const measure = () => {
      const next = dialogPosition(
        { anchor, stage, reservedBottom },
        { width: element.offsetWidth, height: element.offsetHeight },
      );
      setPosition((current) => (current?.left === next.left && current.top === next.top ? current : next));
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(element);
    return () => {
      observer.disconnect();
    };
    // The anchor and the stage are compared by value below.
  }, [anchor.left, anchor.top, anchor.right, anchor.bottom, stage.width, stage.height, reservedBottom, narrow]); // eslint-disable-line react-hooks/exhaustive-deps

  // What the design sending reads is the latest at the time of the send, not at the render that made it.
  const latest = useRef({ controls, place, viewId, session, pictures });
  useLayoutEffect(() => {
    latest.current = { controls, place, viewId, session, pictures };
  });
  const design = useMemo<DesignSending>(
    () => ({
      composerState: (draftId) =>
        designComposerState({
          specification_id: specificationId,
          relative_path: path,
          discussion_draft_id: draftId,
          selection_open: true,
        }),
      submit: async (request, discussionDraft) => {
        const { controls: draftControls, place: sent, viewId: view, session: composer, pictures: take } = latest.current;
        const choices = composerChoices(composer.getSnapshot());
        const saved = await draftControls.ensure(choices);
        return take((clips) =>
          sendDesignRequest(
            {
          draft_id: saved.id,
          draft_revision: saved.revision,
          discussion_draft: discussionDraft,
          current_place: sent.input,
          // The core sends an empty Describe as Polish (D32).
          action: "Describe",
          action_detail: null,
          view_ids: [view],
          submission_id: request.submission_id,
          content_digest: request.content_digest,
          to: request.to,
          answer_only: request.answer_only,
          choice: request.choice,
          refinement_id: request.refinement_id,
            },
            clips,
          ),
        );
      },
      get digestContext() {
        return String(latest.current.controls.draft?.revision ?? 0);
      },
    }),
    [specificationId, path],
  );

  // Changing the kept places or the note changes what Send is allowed to do.
  const keptKey = String(controls.draft?.revision ?? 0);
  useLayoutEffect(() => {
    session.requestState();
  }, [session, keptKey]);

  const { lookAgain: lookingAgain, setLookAgain } = controls;
  const lookAgain = useMemo(
    () => ({
      on: lookingAgain,
      onChange: (on: boolean) => {
        void setLookAgain(on);
      },
    }),
    [lookingAgain, setLookAgain],
  );

  const empty = snapshot.projection.text.trim() === "" && snapshot.draft.attachments.length === 0;
  const advice = sendAdvice({ snapshot, discoveringModels: false, modelName: "The selected model" });
  const places = controls.draft?.places.length ?? 0;
  // The field takes the focus once the composer is loaded (a disabled field cannot), and again after a starter.
  const [starterTicks, setStarterTicks] = useState(0);

  const onKeyDown = (event: KeyboardEvent<HTMLElement>) => {
    if (cancelsOnEscape(event)) {
      event.preventDefault();
      onCancel();
    }
  };

  const element = place.kind === "area" ? null : place;
  const reason = element === null ? null : standInReason(element.reason);
  // Style and Text edit an element; an area has none (REQ-179.8).
  const elementActions = element === null ? {} : edits;
  const stripped = (
    <ToolStrip
      request={{
        disabled: !advice.canSend,
        unavailable: advice.canSend ? null : advice.help,
        onClick: () => {
          void session.submit();
        },
      }}
      anotherPlace={{
        disabled: places >= maximumPlaces,
        unavailable: places >= maximumPlaces ? `A request holds at most ${String(maximumPlaces)} places` : null,
        onClick: onAnotherPlace,
      }}
      {...elementActions}
    />
  );

  return (
    <div
      ref={root}
      className="comment-composer design-selection-dialog"
      role="dialog"
      aria-label="New discussion"
      data-narrow={narrow || undefined}
      data-draft-id={draft.id}
      style={{
        width,
        left: position?.left ?? 0,
        top: position?.top ?? 0,
        // Unplaced until measured, but able to take the focus (a hidden field cannot).
        opacity: position === null ? 0 : undefined,
      }}
      onKeyDown={onKeyDown}
    >
      <div className="design-selection-main">
        <p className="comment-composer-quote">
          <span className="comment-composer-target">{place.label}</span>
          <span aria-hidden="true">·</span>
          <span className="comment-composer-text">{screenLabel}</span>
          {reason !== null && <span className="design-selection-reason">{reason}</span>}
          {element !== null && (
            <span className="design-selection-parent">
              <IconButton
                size="mini"
                label="Select parent"
                shortcut="["
                icon={<Icon name="parentElement" size={10} />}
                onClick={onSelectParent}
              />
            </span>
          )}
        </p>
        <Composer
          draft={draft}
          presentation="inline"
          placeholder={`Comment, or ask the agent about this ${element === null ? "area" : "element"}…`}
          focusRequest={snapshot.loaded && !selection.restored ? 1 + starterTicks : starterTicks}
          design={design}
          lookAgain={lookAgain}
          onPosted={onPosted}
        />
        {empty && (
          <Starters
            kind={place.kind}
            onChoose={(text) => {
              session.setProjection({ text: `${text} `, mentions: [] });
              setStarterTicks((ticks) => ticks + 1);
            }}
          />
        )}
      </div>
      {stripped}
    </div>
  );
}

/** The recipient and visibility a new design draft starts with: what the dialog's composer shows. */
function composerChoices(snapshot: ReturnType<typeof useComposerSnapshot>) {
  return {
    preferences: { ...snapshot.draft.composer_preferences, to: snapshot.to, model: snapshot.model },
    visibility: snapshot.draft.visibility,
  };
}
