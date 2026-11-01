import { type KeyboardEvent, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";

import { Button, Icon, IconButton } from "../../components";
import type { DesignComponent, DesignSystem, SubmitReceipt } from "../../generated/bindings";
import { designComposerState, sendDesignRequest } from "../../ipc/design";
import { Composer } from "../composer/Composer";
import { useComposerRegistry, useComposerSnapshot } from "../composer/ComposerSessions";
import type { DesignSending } from "../composer/composerSession";
import { cancelsOnEscape } from "../composer/escapeCancel";
import { sendAdvice } from "../composer/composerAdvice";
import type { PictureSending } from "./designPictures";
import {
  type DialogPlacement,
  dialogMargin,
  dialogPosition,
  type DialogSide,
  elementOf,
  maximumPlaces,
  standInReason,
} from "./designSelection";
import { Starters } from "./Starters";
import {
  type ComponentActions,
  type ComponentChoice,
  type MoreRequest,
  type StripAction,
  ToolStrip,
} from "./ToolStrip";
import type { DesignDraftControls } from "./useDesignDraft";
import type { DesignSelection, DraftChoices } from "./useDesignSelection";

/**
 * The dialog's width beside its tool strip, and without it (the strip under the composer). Wide
 * enough that the composer's control row shows "To" by name, which it does from 28rem.
 */
const dialogWidth = 700;
const composerWidth = 500;
/** Below this stage width the strip goes under the composer. */
const narrowBelow = 700;

/** A component action the request is sent as (REQ-235.3), naming its component. */
export interface ComponentRequest {
  action: "ComponentEdit" | "ComponentUse";
  component: string;
}

/**
 * What a strip action sends the field's words as (D37): a component action, Variations (REQ-230.1)
 * or a request of the More menu.
 */
type StripRequest = ComponentRequest | { action: "Variations" | MoreRequest; component: null };

/** Style, Text and Remove of the compact controls (REQ-180.1, REQ-180.2, REQ-180.4); an element's direct edits. */
export interface ElementEdits {
  /** Opens the properties panel. */
  style?: StripAction;
  /** Edits the element's text in place. */
  text?: StripAction;
  /** Removes the element from the file. */
  remove?: StripAction;
}

/** Why Variations is off for a request of several places: the core refuses it too (REQ-230). */
const variationsOnePlace = "Variations work on one place at a time";
/** Why Variations is off for a part of a canvas screen: the core refuses it too (REQ-230). */
const variationsWholeScreen = "Open the design file for Variations";

/**
 * The project's design system as the dialog offers it (REQ-235.3, D67): Component in the strip
 * lists its components; Edit of a component in another specification goes to its gallery.
 */
export interface DialogDesignSystem {
  system: DesignSystem;
  /** Opens the design system's gallery with `component` selected (Edit outside its specification). */
  onEdit: (component: DesignComponent) => void;
}

/**
 * The selected element's controls, with direct edits independent of the discussion composer.
 * Discuss opens the request field explicitly; selection and parent/child navigation keep the
 * keyboard in the design. The quote line names the element and design. In a request, the To chip,
 * attachments and Send belong to the composer, with agent actions beside it and starters while
 * the field is empty. The composer is the unposted inline discussion on the element; with
 * `design` its Send posts the design request: the kept places, the note and this selection as
 * the last place. For your own agent, the model menu holds the request's look-again switch (D14).
 * Escape closes the selection and keeps unsent words with the element. On an area
 * (REQ-236) the quote line reads “Area · ‹design›”, and the strip has no element actions and the
 * line no parent control.
 */
export function SelectionDialog({
  selection,
  screenLabel,
  quote = null,
  specificationId,
  path,
  viewIds,
  controls,
  placement,
  onCancel,
  onAnotherPlace,
  onSelectParent,
  onSelectChild,
  onPosted,
  keepCompanions,
  edits = {},
  linkToScreen,
  pictures,
  designSystem,
  componentRequest,
}: {
  selection: DesignSelection;
  /** The design's name (on a canvas, the screen's) in the quote line. */
  screenLabel: string;
  /**
   * The whole quote line when the request's places are on several screens of a canvas ("‹n›
   * elements on ‹m› screens", "Area · ‹screen›, ‹screen›"), else `null`.
   */
  quote?: string | null;
  specificationId: string;
  /** The design or canvas the request's draft belongs to. */
  path: string;
  /**
   * The registered views of the shown screens of the request's places at the time of the send,
   * whose blocked requests and loaded files go with the request.
   */
  viewIds: () => string[];
  controls: DesignDraftControls;
  placement: DialogPlacement;
  onCancel: () => void;
  onAnotherPlace: () => void;
  /** The ↑ control and `[`: selects the parent of the selected element (REQ-179.1). */
  onSelectParent: () => void;
  /** Selects the first child with its own source location. */
  onSelectChild: () => void;
  onPosted: (receipt: SubmitReceipt) => void;
  /** Keeps the other screens' parts of an area drawn across screens before the send (REQ-236.1). */
  keepCompanions?: (choices: DraftChoices) => Promise<boolean>;
  /** Style and Text of the tool strip (REQ-180.1, REQ-180.2); none on a canvas's overview. */
  edits?: ElementEdits;
  /**
   * More ▸ Link to screen: on a canvas, starts a step from the selection as the round handle does
   * (REQ-234). Its presence also says the dialog is on a canvas: off a canvas the entry is not
   * offered, and Variations needs a whole screen.
   */
  linkToScreen?: StripAction;
  /** Takes the request's pictures as it is sent (REQ-183). */
  pictures: PictureSending;
  /** The project's design system with components, or `null` (no Component in the strip). */
  designSystem: DialogDesignSystem | null;
  /** What Send sends this selection as when Edit component opened it, else `null` (Describe). */
  componentRequest: ComponentRequest | null;
}) {
  const { place, draft } = selection;
  const registry = useComposerRegistry();
  const session = registry.session(draft);
  const snapshot = useComposerSnapshot(session);
  // Direct editing keeps the keyboard in the design. The composer opens on request, and by itself
  // for an element that still holds unsent words, until the person closes it.
  const [requestChoice, setRequestChoice] = useState<boolean | null>(componentRequest !== null ? true : null);
  const requestOpen = requestChoice ?? snapshot.projection.text.trim() !== "";
  const root = useRef<HTMLDivElement>(null);
  const [position, setPosition] = useState<{ left: number; top: number } | null>(null);
  const narrow = placement.stage.width < narrowBelow;
  const width = Math.max(
    0,
    Math.min(
      requestOpen ? (narrow ? composerWidth : dialogWidth) : 420,
      placement.stage.width - 2 * dialogMargin,
    ),
  );
  const { anchor, stage, reservedBottom } = placement;
  // The side the dialog took for this anchor, kept while only its own size changes.
  const side = useRef<{ anchor: string; side: DialogSide } | null>(null);

  useLayoutEffect(() => {
    const element = root.current;
    if (element === null) return;
    const anchorKey = [anchor.left, anchor.top, anchor.right, anchor.bottom, stage.width, stage.height, reservedBottom].join();
    const measure = () => {
      const kept = side.current?.anchor === anchorKey ? side.current.side : null;
      const next = dialogPosition(
        { anchor, stage, reservedBottom },
        { width: element.offsetWidth, height: element.offsetHeight },
        kept,
      );
      side.current = { anchor: anchorKey, side: next.side };
      setPosition((current) => (current?.left === next.left && current.top === next.top ? current : { left: next.left, top: next.top }));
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
  const latest = useRef({ controls, place, viewIds, session, pictures, componentRequest, keepCompanions });
  useLayoutEffect(() => {
    latest.current = { controls, place, viewIds, session, pictures, componentRequest, keepCompanions };
  });
  // A strip action sends the field's words as that action (D37); Send uses the dialog's own.
  const sendingAs = useRef<StripRequest | null>(null);
  // Variations chosen in the compact controls waits for the request to open: the composer carries the send.
  const variationsQueued = useRef(false);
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
        const { controls: draftControls, place: sent, session: composer, pictures: take, keepCompanions: keep } =
          latest.current;
        const component = sendingAs.current ?? latest.current.componentRequest;
        const choices = composerChoices(composer.getSnapshot());
        // An area across screens: its other screens' parts go first, as kept places.
        if (keep !== undefined && !(await keep(choices))) {
          throw new Error("The area on the other screens could not be kept. Nothing was sent.");
        }
        const saved = await draftControls.ensure(choices);
        const views = latest.current.viewIds();
        return take((clips) =>
          sendDesignRequest(
            {
          draft_id: saved.id,
          draft_revision: saved.revision,
          discussion_draft: discussionDraft,
          current_place: sent.input,
          // The core sends an empty Describe as Polish (D32).
          action: component?.action ?? "Describe",
          action_detail: component?.component ?? null,
          view_ids: views,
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

  // The dialog's session answers for the design while the dialog is open, whether or not its
  // composer is: the strip's actions and an empty field's Polish depend on that answer.
  useLayoutEffect(() => {
    session.attachDesign(design);
    return () => {
      session.attachDesign(null);
    };
  }, [session, design]);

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
  const advice = sendAdvice({
    snapshot,
    discoveringModels: false,
    modelName: "The selected model",
    latestRunFailed: false,
  });
  const places = controls.draft?.places.length ?? 0;
  // The field takes the focus once the composer is loaded (a disabled field cannot), and again after a starter.
  const [starterTicks, setStarterTicks] = useState(0);

  const onKeyDown = (event: KeyboardEvent<HTMLElement>) => {
    if (cancelsOnEscape(event)) {
      event.preventDefault();
      event.stopPropagation();
      onCancel();
    }
  };

  const element = elementOf(place);
  const reason = element === null ? null : standInReason(element.reason);
  const component =
    element === null || designSystem === null || designSystem.system.components.length === 0
      ? undefined
      : componentActions(designSystem.system, element.tag, specificationId, advice.canSend ? null : advice.help);
  // Style, Text and Component act on an element; an area or a whole screen has none (REQ-179.8).
  const elementActions = component === undefined ? {} : { component };
  /** Sends the field's words (or nothing) as a strip action (D37). */
  const sendAs = useCallback(
    (request: StripRequest) => {
      sendingAs.current = request;
      void session.submit().finally(() => {
        sendingAs.current = null;
      });
    },
    [session],
  );
  useEffect(() => {
    if (!variationsQueued.current || !requestOpen || !snapshot.loaded) return;
    variationsQueued.current = false;
    sendAs({ action: "Variations", component: null });
  }, [requestOpen, snapshot.loaded, sendAs]);
  /**
   * Edit sends at once in the design system's own specification, else opens its gallery with the
   * component selected; Use here sends at once on this screen (D37, D52).
   */
  const chooseComponent = (choice: ComponentChoice) => {
    const chosen = designSystem?.system.components.find((candidate) => candidate.tag === choice.tag);
    if (designSystem === null || chosen === undefined) return;
    if (choice.kind === "edit" && designSystem.system.specification_id !== specificationId) {
      designSystem.onEdit(chosen);
      return;
    }
    sendAs({ action: choice.kind === "edit" ? "ComponentEdit" : "ComponentUse", component: chosen.tag });
  };
  // Variations vary one place, and on a canvas a whole screen; the core refuses anything else too.
  const variationsRefused =
    places > 0 || selection.companions.length > 0
      ? variationsOnePlace
      : linkToScreen !== undefined && place.kind !== "screen"
        ? variationsWholeScreen
        : null;
  // In the strip the composer also says whether it can send; the compact controls open it first.
  const variationsUnavailable = variationsRefused ?? (advice.canSend ? null : advice.help);
  const anotherPlaceUnavailable =
    places >= maximumPlaces ? `A request holds at most ${String(maximumPlaces)} places` : null;
  const stripped = (
    <ToolStrip
      emptyField={empty}
      request={{
        disabled: !advice.canSend,
        unavailable: advice.canSend ? null : advice.help,
        onClick: () => {
          void session.submit();
        },
      }}
      variations={{
        disabled: variationsUnavailable !== null,
        unavailable: variationsUnavailable,
        onClick: () => {
          sendAs({ action: "Variations", component: null });
        },
      }}
      anotherPlace={{
        disabled: anotherPlaceUnavailable !== null,
        unavailable: anotherPlaceUnavailable,
        onClick: onAnotherPlace,
      }}
      {...elementActions}
      onComponent={chooseComponent}
      more={{
        unavailable: advice.canSend ? null : advice.help,
        onRequest: (action) => {
          sendAs({ action, component: null });
        },
        linkToScreen: linkToScreen ?? null,
      }}
    />
  );

  return (
    <div
      ref={root}
      className="comment-composer design-selection-dialog"
      role="dialog"
      aria-label={requestOpen ? "New discussion" : "Design selection"}
      data-narrow={!requestOpen || narrow || undefined}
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
          {quote === null ? (
            <>
              <span className="comment-composer-target">{place.label}</span>
              <span aria-hidden="true">·</span>
              <span className="comment-composer-text">{screenLabel}</span>
            </>
          ) : (
            <span className="comment-composer-target">{quote}</span>
          )}
          {reason !== null && <span className="design-selection-reason">{reason}</span>}
          <span className="design-selection-parent">
            {element !== null && (
              <>
                <IconButton
                  size="mini"
                  label="Select parent"
                  shortcut="["
                  icon={<Icon name="parentElement" size={10} />}
                  onClick={onSelectParent}
                />
                <IconButton
                  size="mini"
                  label="Select child"
                  shortcut="]"
                  icon={<Icon name="disclosureExpanded" size={10} />}
                  onClick={onSelectChild}
                />
              </>
            )}
            <IconButton
              size="mini"
              label={requestOpen ? "Close request" : "Clear selection"}
              icon={<Icon name="close" size={10} />}
              onClick={() => {
                if (requestOpen) setRequestChoice(false);
                else onCancel();
              }}
            />
          </span>
        </p>
        <div className="design-selection-actions" role="toolbar" aria-label="Selection actions">
          <Button
            size="small"
            variant="borderless"
            aria-expanded={requestOpen}
            onClick={() => {
              setRequestChoice(!requestOpen);
            }}
          >
            <Icon name="agent" size={14} />
            Discuss…
          </Button>
          {!requestOpen && (
            <Button
              size="small"
              variant="borderless"
              disabled={variationsRefused !== null}
              title={variationsRefused ?? undefined}
              onClick={() => {
                variationsQueued.current = true;
                setRequestChoice(true);
              }}
            >
              Variations
            </Button>
          )}
          {element !== null &&
            (["style", "text", "remove"] as const).map((name) => {
              const action = edits[name];
              if (action === undefined) return null;
              return (
                <Button
                  key={name}
                  size="small"
                  variant="borderless"
                  disabled={action.disabled}
                  title={action.unavailable ?? undefined}
                  onClick={action.onClick}
                >
                  {name === "style" ? "Style" : name === "text" ? "Text" : "Remove"}
                </Button>
              );
            })}
          {!requestOpen && (
            <Button
              size="small"
              variant="borderless"
              disabled={anotherPlaceUnavailable !== null}
              title={anotherPlaceUnavailable ?? undefined}
              onClick={onAnotherPlace}
            >
              Another place
            </Button>
          )}
        </div>
        {requestOpen && (
          <Composer
            draft={draft}
            presentation="inline"
            placeholder={
              componentRequest?.action === "ComponentEdit"
                ? `What should change in ${componentRequest.component}?`
                : `Comment, or ask the agent about this ${element !== null ? "element" : place.kind === "screen" ? "screen" : "area"}…`
            }
            focusRequest={snapshot.loaded && !selection.restored ? 1 + starterTicks : starterTicks}
            lookAgain={lookAgain}
            onPosted={onPosted}
          />
        )}
        {requestOpen && empty && (
          <Starters
            kind={place.kind}
            onChoose={(text) => {
              session.setProjection({ text: `${text} `, mentions: [] });
              setStarterTicks((ticks) => ticks + 1);
            }}
          />
        )}
      </div>
      {requestOpen && stripped}
    </div>
  );
}

/**
 * Component in the strip for an element with tag `tag` (REQ-235.3, D52): Edit when the tag is a
 * component of the design system (outside its specification only when its gallery shows it, since
 * Edit selects it there) and Use here for each component. `unavailable` is why nothing can be
 * sent now.
 */
function componentActions(
  system: DesignSystem,
  tag: string,
  specificationId: string,
  unavailable: string | null,
): ComponentActions {
  const instance = system.components.find((candidate) => candidate.tag === tag) ?? null;
  const inSystem = system.specification_id === specificationId;
  return {
    edit: instance === null || (!inSystem && instance.gallery_offset === null) ? null : instance.tag,
    use: system.components.map((candidate) => candidate.tag),
    unavailable,
  };
}

/** The recipient and visibility a new design draft starts with: what the dialog's composer shows. */
function composerChoices(snapshot: ReturnType<typeof useComposerSnapshot>) {
  return {
    preferences: { ...snapshot.draft.composer_preferences, to: snapshot.to, model: snapshot.model },
    visibility: snapshot.draft.visibility,
  };
}
