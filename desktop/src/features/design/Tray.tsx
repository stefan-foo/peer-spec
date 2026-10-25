import { useRef, useState } from "react";

import { Button, Icon, IconButton, InlineNotice, MenuButton, ModalDialog } from "../../components";
import type { ComposerRecipient, DesignDraft, DesignPlace, SubmitReceipt } from "../../generated/bindings";
import { submissionReceipt } from "../../ipc/composer";
import { submitDesignRequest } from "../../ipc/design";
import { failureCode } from "../../ipc/host";
import { submissionDigest } from "../composer/submissionDigest";
import { submitOnce } from "../composer/submitFlow";
import { draftHasWords } from "./designSelection";
import type { DesignDraftControls } from "./useDesignDraft";

/** How the tray's Send names where the request goes. */
function sendLabel(to: ComposerRecipient): string {
  switch (to.kind) {
    case "chat":
      return "Post to chat";
    case "own_agent":
      return "Send to agent";
    case "person_agent":
      return "Send to their agent";
  }
}

/** What a chip calls its place: the element's accessible name, its text or its role. */
function chipLabel(place: DesignPlace): string {
  if (place.not_found) return "Not found";
  const name = place.details.name.trim();
  if (name !== "") return name;
  const target = place.target;
  const excerpt = typeof target === "object" && "Element" in target ? target.Element.stand_in?.text_excerpt.trim() : "";
  if (excerpt !== undefined && excerpt !== "") return excerpt;
  return place.details.role !== "" ? place.details.role : "element";
}

/** What the person sees on hovering a chip: the place's words, or why it cannot be sent. */
function chipTitle(place: DesignPlace): string {
  if (place.not_found) return "This element is no longer in the design. Remove it, or pick it again.";
  return place.words.trim() === "" ? chipLabel(place) : place.words;
}

/**
 * The tray of kept places (SPEC-024 REQ-178.2, design §14): at the bottom of the design while the
 * request holds places. It lists them as numbered chips, each removable (a place the design no
 * longer has reads "Not found" and blocks Send until it is removed), takes a note for the whole
 * request, and sends the places together (Describe, or Polish when no place or note holds words).
 * Clear, in its menu, discards the request after the person confirms. A send names a retry
 * identity that it keeps while its outcome is unknown, so a second click cannot post twice.
 */
export function Tray({
  draft,
  controls,
  viewId,
  notShown,
  onPosted,
}: {
  draft: DesignDraft;
  controls: DesignDraftControls;
  /** The registered view of the design, whose blocked requests and loaded files go with the request. */
  viewId: string;
  /** Places the design does not draw at the size shown (REQ-179.3). */
  notShown: number;
  onPosted: (receipt: SubmitReceipt) => void;
}) {
  const [note, setNote] = useState(draft.body);
  const [sending, setSending] = useState(false);
  const [failure, setFailure] = useState<string | null>(null);
  const [confirmingClear, setConfirmingClear] = useState(false);
  const [menuOpen, setMenuOpen] = useState(false);
  // The identity of a send whose outcome is not known; a retry replays it.
  const identity = useRef<{ id: string; revision: number; digest: string } | null>(null);

  const missing = draft.places.some((place) => place.not_found);
  const unavailable = missing ? "Remove the places that were not found first" : null;

  const send = async () => {
    setSending(true);
    setFailure(null);
    try {
      await controls.setNote(note);
      const head = await controls.ensure({ preferences: draft.preferences, visibility: draft.visibility });
      const action = draftHasWords(head) ? "Describe" : "Polish";
      if (identity.current?.revision !== head.revision) {
        identity.current = {
          id: crypto.randomUUID(),
          revision: head.revision,
          digest: await submissionDigest(`design\u0000${head.id}\u0000${String(head.revision)}\u0000${action}`, head.preferences.to, false),
        };
      }
      const { id, digest } = identity.current;
      const outcome = await submitOnce(
        {
          submissionReceipt,
          submitAndAct: (request) =>
            submitDesignRequest({
              draft_id: request.draft_id,
              draft_revision: request.draft_revision,
              discussion_draft: null,
              current_place: null,
              action,
              action_detail: null,
              view_ids: [viewId],
              submission_id: request.submission_id,
              content_digest: request.content_digest,
              to: request.to,
              answer_only: false,
              choice: null,
              refinement_id: null,
            }),
        },
        {
          draft_id: head.id,
          draft_revision: head.revision,
          submission_id: id,
          content_digest: digest,
          to: head.preferences.to,
          answer_only: false,
          choice: null,
          refinement_id: null,
        },
      );
      if (outcome.kind === "committed") {
        identity.current = null;
        onPosted(outcome.receipt);
      } else if (outcome.kind === "refused") {
        // A refusal rolled everything back: the identity is retired.
        identity.current = null;
        setFailure(outcome.code === "mixed_specifications" ? "Send these separately" : outcome.message);
      } else {
        setFailure(outcome.message);
      }
    } catch (error: unknown) {
      setFailure(failureCode(error) === "mixed_specifications" ? "Send these separately" : String(error));
    } finally {
      setSending(false);
    }
  };

  return (
    <section className="design-tray" aria-label="Kept places">
      <div className="design-tray-chips">
        {draft.places.map((place) => (
          <span key={place.number} className="design-chip" data-not-found={place.not_found || undefined} title={chipTitle(place)}>
            <span className="design-chip-number">{place.number}</span>
            <span className="design-chip-label">{chipLabel(place)}</span>
            <IconButton
              size="mini"
              label={`Remove place ${String(place.number)}`}
              icon={<Icon name="close" size={10} />}
              onClick={() => {
                void controls.takePlace(place.number);
              }}
            />
          </span>
        ))}
      </div>
      {failure !== null && (
        <InlineNotice
          onDismiss={() => {
            setFailure(null);
          }}
        >
          {failure}
        </InlineNotice>
      )}
      <div className="design-tray-row">
        <input
          className="design-tray-note"
          type="text"
          value={note}
          placeholder="Note for the whole request"
          aria-label="Note for the whole request"
          onChange={(event) => {
            setNote(event.target.value);
          }}
          onBlur={() => {
            void controls.setNote(note);
          }}
          onKeyDown={(event) => {
            if (event.key === "Enter" && !event.nativeEvent.isComposing) {
              event.preventDefault();
              void controls.setNote(note);
            }
          }}
        />
        {notShown > 0 && <span className="design-tray-caption">{`${String(notShown)} not shown at this size`}</span>}
        <MenuButton
          label="More tray actions"
          icon={<Icon name="more" size={14} />}
          variant="borderless"
          size="small"
          open={menuOpen}
          onOpenChange={setMenuOpen}
          actions={[
            {
              label: "Clear…",
              onSelect: () => {
                setConfirmingClear(true);
              },
            },
          ]}
        />
        <Button
          variant="prominent"
          size="small"
          disabled={sending || missing}
          title={unavailable ?? undefined}
          onClick={() => {
            void send();
          }}
        >
          {sendLabel(draft.preferences.to)}
        </Button>
      </div>
      {confirmingClear && (
        <ModalDialog
          title="Clear this request?"
          onCancel={() => {
            setConfirmingClear(false);
          }}
          dismissOnOutsidePress
        >
          <div className="dialog-form">
            <p className="dialog-note">The kept places and the note are discarded.</p>
            <div className="dialog-actions">
              <Button
                autoFocus
                onClick={() => {
                  setConfirmingClear(false);
                }}
              >
                Cancel
              </Button>
              <Button
                variant="destructive"
                onClick={() => {
                  setConfirmingClear(false);
                  void controls.clear();
                }}
              >
                Clear
              </Button>
            </div>
          </div>
        </ModalDialog>
      )}
    </section>
  );
}
