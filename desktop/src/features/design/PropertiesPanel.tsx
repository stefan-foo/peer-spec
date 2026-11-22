import { commandShortcutLabel } from "../../app/appCommands";
import { Button, Icon, IconButton, PopUpButton } from "../../components";
import type { ComputedStyles, CustomProperty } from "../../generated/bindings";
import { ColourWell, TokenPopUp, ValueText } from "./DesignValueFields";
import {
  type PanelProperty,
  familyValue,
  genericFamilies,
  panelSections,
  sharedValue,
  shownValue,
  tokenMatching,
  tokensFor,
  unpaintedBackground,
  weights,
} from "./designValues";

/** An element the panel edits: its offset and the computed styles the frame last reported. */
export interface PanelTarget {
  offset: number;
  styles: ComputedStyles;
}

/** What the panel does with a value: preview it on every target, put the targets back, or apply it. */
export interface PanelValueActions {
  onPreview: (row: PanelProperty, value: string) => void;
  onRevert: () => void;
  onApply: (row: PanelProperty, value: string) => void;
}

/** The id of the font families every font field suggests. */
const familyList = "design-font-families";

/** The first family of a computed `font-family` list, unquoted. */
function firstFamily(families: string): string {
  return (families.split(",")[0] ?? "").trim().replace(/^["']|["']$/g, "");
}

/**
 * One property of the selected elements (SPEC-024 REQ-180.2): the design's fitting custom properties
 * first, then a free value (a colour well and text for colours, a stepping text field for lengths,
 * suggested families for fonts, the weights for weights). Elements whose values differ show "Mixed".
 */
function PropertyRow({
  row,
  values,
  tokens,
  disabled,
  actions,
}: {
  row: PanelProperty;
  values: readonly string[];
  tokens: readonly CustomProperty[];
  disabled: boolean;
  actions: PanelValueActions;
}) {
  const shared = sharedValue(values);
  const mixed = shared?.mixed === true;
  const value = shared === null || shared.mixed ? "" : shared.value;
  const fitting = tokensFor(row, tokens);
  const preview = (next: string) => {
    actions.onPreview(row, next);
  };
  const apply = (next: string) => {
    actions.onApply(row, row.kind === "family" ? familyValue(next) : next);
  };
  const placeholder = mixed ? "Mixed" : undefined;
  let free;
  if (row.kind === "weight") {
    const options = weights.includes(value) || value === "" ? weights : [value, ...weights];
    free = (
      <PopUpButton
        label={row.label}
        size="small"
        disabled={disabled}
        value={value}
        options={[
          ...(value === "" ? [{ value: "", label: mixed ? "Mixed" : "", disabled: true }] : []),
          ...options.map((weight) => ({ value: weight, label: weight })),
        ]}
        onChange={apply}
      />
    );
  } else {
    free = (
      <ValueText
        label={row.label}
        value={row.kind === "family" ? firstFamily(value) : shownValue(row.kind, value)}
        placeholder={placeholder}
        steps={row.kind === "length"}
        list={row.kind === "family" ? familyList : undefined}
        disabled={disabled}
        onPreview={preview}
        onRevert={actions.onRevert}
        onApply={apply}
      />
    );
  }
  return (
    <div className="design-property">
      <span className="design-property-label">{row.label}</span>
      <span className="design-property-value">
        {fitting.length > 0 && (
          <TokenPopUp
            label={`${row.label} token`}
            tokens={fitting}
            chosen={mixed ? null : tokenMatching(value, fitting)}
            disabled={disabled}
            onChoose={(token) => {
              apply(`var(${token.name})`);
            }}
          />
        )}
        {row.kind === "colour" && (
          <ColourWell
            label={`${row.label} colour`}
            value={mixed || (row.property === "BackgroundColor" && unpaintedBackground(value)) ? "" : value}
            disabled={disabled}
            onPreview={preview}
            onApply={apply}
          />
        )}
        {free}
      </span>
    </div>
  );
}

/**
 * The properties panel (SPEC-024 REQ-180.2, REQ-180.4, design §25): the Text, Fill, Layout and
 * Corners properties of the selected elements with their computed values, and Duplicate and Remove
 * for a single element (no width, height, Move or handles, D58). Every value is applied to every
 * target at once; while a value is being stepped or picked it previews in the frame. The surface
 * places it in the stage's side slot, which it shares with Version history. With `unavailable`
 * (a guest, scripts off) every control is disabled and says why.
 */
export function PropertiesPanel({
  targets,
  tokens,
  unavailable,
  busy,
  actions,
  onDuplicate,
  onRemove,
  onClose,
}: {
  targets: readonly PanelTarget[];
  tokens: readonly CustomProperty[];
  /** Why nothing here can be changed now, or `null`. */
  unavailable: string | null;
  /** A change is being written. */
  busy: boolean;
  actions: PanelValueActions;
  onDuplicate: () => void;
  onRemove: () => void;
  onClose: () => void;
}) {
  const disabled = unavailable !== null || busy;
  const single = targets.length === 1;
  const families = [
    ...new Set([...targets.map((target) => firstFamily(target.styles.font_family)), ...genericFamilies]),
  ].filter((family) => family !== "");
  return (
    <aside className="design-side-panel properties-panel" aria-label="Properties">
      <header className="design-side-panel-header">
        <h2 className="design-side-panel-title">
          Properties
          {targets.length > 1 && <span className="properties-count">{`${String(targets.length)} elements`}</span>}
        </h2>
        <IconButton
          size="small"
          label="Close"
          shortcut={commandShortcutLabel("design_properties")}
          icon={<Icon name="close" size={12} />}
          onClick={onClose}
        />
      </header>
      {targets.length === 0 ? (
        <p className="design-side-panel-empty">No selection</p>
      ) : (
        <>
          <div className="design-side-panel-body" title={unavailable ?? undefined}>
            {panelSections.map((section) => (
              <section key={section.title} className="properties-section" aria-label={section.title}>
                <h3 className="properties-section-title">{section.title}</h3>
                {section.rows.map((row) => (
                  <PropertyRow
                    key={row.property}
                    row={row}
                    values={targets.map((target) => target.styles[row.computed])}
                    tokens={tokens}
                    disabled={disabled}
                    actions={actions}
                  />
                ))}
              </section>
            ))}
            <datalist id={familyList}>
              {families.map((family) => (
                <option key={family} value={family} />
              ))}
            </datalist>
          </div>
          <footer className="design-side-panel-footer">
            <Button
              size="small"
              disabled={disabled || !single}
              title={unavailable ?? (single ? undefined : "Select one element")}
              onClick={onDuplicate}
            >
              Duplicate
            </Button>
            <Button
              size="small"
              disabled={disabled || !single}
              title={unavailable ?? (single ? undefined : "Select one element")}
              onClick={onRemove}
            >
              Remove
            </Button>
          </footer>
        </>
      )}
    </aside>
  );
}
