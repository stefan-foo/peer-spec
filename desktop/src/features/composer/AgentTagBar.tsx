import { Button, Icon, IconButton, SegmentedControl } from "../../components";
import { personColorOf } from "../collaboration/personColor";
import { type AgentAction, type AgentTag, actionLabels, agentOf } from "./agentTag";

/**
 * The agent tag in the composer's bar (SPEC-018 design §4.1, REQ-114.1–4): the chip, the tag's
 * single state, and the Ask / Edit choice. Tagged, the chip names your agent (or "‹Name›'s agent",
 * in that person's colour, REQ-115.2) with a ✕ that makes the message plain; untagged, it is an "@ Agent" button that tags it. Ask / Edit is greyed while
 * untagged, with a tooltip saying why. A dimmed (stale) chip stays on and says so in its tooltip.
 */
export function AgentTagBar({
  tag,
  stale,
  disabled,
  editUnavailable,
  removable,
  onToggle,
  onAction,
}: {
  tag: AgentTag;
  /** Another person wrote since your last message to your agent (REQ-114.4). */
  stale: boolean;
  /** Nothing can change now (a message is being sent). */
  disabled: boolean;
  /** Why Edit cannot be chosen (its tooltip), `null` when it can; the core decides (`agent_mode_unavailable`). */
  editUnavailable: string | null;
  /** Whether the tag can be removed; a project discussion always addresses your agent. */
  removable: boolean;
  onToggle: () => void;
  onAction: (action: AgentAction) => void;
}) {
  const owner = tag.owner;
  const name = owner === undefined ? "Agent" : agentOf(owner);
  const staleTitle = owner === undefined ? "Still asking your agent" : `Still asking ${name}`;
  const segments = (["ask", "edit"] as const).map((action) => ({
    value: action,
    label: actionLabels[action],
    disabled: action === "edit" && editUnavailable !== null && tag.action !== "edit",
  }));
  return (
    <>
      {tag.tagged ? (
        <span
          className="composer-tag"
          data-stale={stale || undefined}
          title={
            stale
              ? staleTitle
              : owner === undefined
                ? "Your agent is tagged (Alt+1)"
                : `${name} is tagged (Alt+1)`
          }
        >
          <span
            className="composer-tag-avatar"
            style={
              owner === undefined
                ? undefined
                : { background: `var(--person-${String(personColorOf(owner, null))})` }
            }
            aria-hidden="true"
          >
            ›_
          </span>
          <span className="composer-tag-name">{name}</span>
          {stale && <span className="ps-visually-hidden">{staleTitle}</span>}
          {removable && (
            <IconButton
              size="mini"
              variant="borderless"
              label="Remove agent tag"
              shortcut="Alt+1"
              disabled={disabled}
              icon={<Icon name="close" size={10} />}
              onClick={onToggle}
            />
          )}
        </span>
      ) : (
        <Button
          size="small"
          variant="borderless"
          title="Tag your agent (Alt+1)"
          disabled={disabled}
          onClick={onToggle}
        >
          @ Agent
        </Button>
      )}
      <span title={tag.tagged ? (editUnavailable ?? undefined) : "Tag your agent to choose Ask or Edit"}>
        <SegmentedControl<AgentAction>
          label="Agent action"
          size="small"
          segments={segments}
          value={tag.action}
          disabled={disabled || !tag.tagged}
          onChange={onAction}
        />
      </span>
    </>
  );
}
