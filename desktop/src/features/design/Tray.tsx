import { useEffect, useLayoutEffect, useRef, useState } from "react";

import { Button, Icon, IconButton, InlineNotice, MenuButton, ModalDialog, Switch } from "../../components";
import type { ComposerRecipient, DesignDraft, DesignPlace, SubmitReceipt } from "../../generated/bindings";
import { describeFailure, failureCode } from "../../ipc/host";
import { KeptPlacesSend } from "./KeptPlacesSend";
import type { PictureSending } from "./designPictures";
import { areaRegion } from "./designSelection";
import type { DesignDraftControls } from "./useDesignDraft";

/** How long after the last keystroke the note is saved, in milliseconds. */
const noteSaveDelayMilliseconds = 500;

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

/**
 * What a chip calls its place: “Area” for an area, “Whole design” for a screen, else the element's
 * accessible name, its text or its role.
 */
function chipLabel(place: DesignPlace): string {
  if (place.not_found) return "Not found";
  if (areaRegion(place) !== null) return "Area";
  if (place.target === "Screen") return "Whole design";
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

/** The look-again switch's name: what it does, for the tooltip and assistive technology. */
export const lookAgainLabel = "Look again at the result";

/**
 * The tray of kept places (SPEC-024 REQ-178.2, design §14): at the bottom of the design while the
 * request holds places. It lists them as numbered chips, each removable (a place the design no
 * longer has reads "Not found" and blocks Send until it is removed), takes a note for the whole
 * request, and sends the places together (Describe; the core posts an empty request as Polish, D32).
 * For your own agent it has the look-again switch (REQ-185.5, D14): on, Peer Spec shows the agent a
 * picture of its result once and lets it fix what it sees.
 * Clear, in its menu, discards the request after the person confirms. A send names a retry
 * identity that it keeps while its outcome is unknown, so a second click cannot post twice.
 */
export function Tray({
  draft,
  controls,
  viewIds,
  notShown,
  onPosted,
  pictures,
}: {
  draft: DesignDraft;
  controls: DesignDraftControls;
  /**
   * The registered views of the shown screens of the request's places at the time of the send,
   * whose blocked requests and loaded files go with the request.
   */
  viewIds: () => string[];
  /** Places the design does not draw at the size shown (REQ-179.3). */
  notShown: number;
  onPosted: (receipt: SubmitReceipt) => void;
  /** Takes the request's pictures as it is sent (REQ-183). */
  pictures: PictureSending;
}) {
  const [note, setNote] = useState(draft.body);
  const [sending, setSending] = useState(false);
  const [failure, setFailure] = useState<string | null>(null);
  const [confirmingClear, setConfirmingClear] = useState(false);
  const [menuOpen, setMenuOpen] = useState(false);
  // Keeps the identity of a send whose outcome is not known, so a retry replays it.
  const [sender] = useState(() => new KeptPlacesSend());

  // The note is saved a moment after the last keystroke, when the field loses the focus, on Enter
  // and when the tray goes away, so words typed here are not lost.
  const latest = useRef({ controls, note });
  useLayoutEffect(() => {
    latest.current = { controls, note };
  });
  useEffect(() => {
    if (note === draft.body) return;
    const timer = window.setTimeout(() => {
      void latest.current.controls.setNote(latest.current.note);
    }, noteSaveDelayMilliseconds);
    return () => {
      window.clearTimeout(timer);
    };
  }, [note, draft.body]);
  useEffect(
    () => () => {
      // A change to another design is refused by the draft itself, so this reaches this draft only.
      void latest.current.controls.setNote(latest.current.note);
    },
    [],
  );

  const missing = draft.places.some((place) => place.not_found);
  const unavailable = missing ? "Remove the places that were not found first" : null;

  const send = async () => {
    setSending(true);
    setFailure(null);
    try {
      await controls.setNote(note);
      const head = await controls.ensure({ preferences: draft.preferences, visibility: draft.visibility });
      const outcome = await sender.send(head, viewIds(), pictures);
      if (outcome.kind === "committed") {
        onPosted(outcome.receipt);
      } else if (outcome.kind === "refused") {
        setFailure(outcome.code === "mixed_specifications" ? "Send these separately" : outcome.message);
      } else {
        setFailure(outcome.message);
      }
    } catch (error: unknown) {
      setFailure(failureCode(error) === "mixed_specifications" ? "Send these separately" : describeFailure(error));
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
        {draft.preferences.to.kind === "own_agent" && (
          <span className="design-tray-look-again" title={lookAgainLabel}>
            <span aria-hidden="true">Look again</span>
            <Switch
              label={lookAgainLabel}
              checked={draft.look_again}
              onChange={(on) => {
                void controls.setLookAgain(on);
              }}
            />
          </span>
        )}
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
