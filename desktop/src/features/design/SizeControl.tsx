import { type RefObject, type SyntheticEvent, useRef, useState } from "react";

import { Button, Icon, type MenuAction, MenuPopup } from "../../components";
import { DesignPopover } from "./DesignPopover";
import {
  type DesignSize,
  customSize,
  customSizeLimits,
  deviceGroups,
  deviceSize,
  fitWidth,
  isDevice,
  rotated,
  scaleLabel,
  sizeLabel,
} from "./designSizes";

/**
 * The size control of the design bar (SPEC-024 REQ-175.1): one menu with Fit width, the named
 * devices, Custom… and Rotate. The button shows the current size as "‹w› × ‹h›" with its name and,
 * when the design is scaled down to fit, the scale.
 */
export function SizeControl({
  size,
  scale,
  compact = false,
  onChange,
}: {
  size: DesignSize;
  /** The scale the design is shown at; below 1 it is shown next to the size. */
  scale: number;
  /** A narrow bar: a device's name is left out and the dimensions stay. */
  compact?: boolean;
  onChange: (size: DesignSize) => void;
}) {
  const [menuOpen, setMenuOpen] = useState(false);
  const [customOpen, setCustomOpen] = useState(false);
  const button = useRef<HTMLButtonElement>(null);
  const label = sizeLabel(size);
  const scaled = scaleLabel(scale);

  const actions: MenuAction[] = [
    {
      label: "Fit width",
      checked: size.kind === "fit",
      onSelect: () => {
        onChange(fitWidth);
      },
    },
    ...deviceGroups.map(
      (group): MenuAction => ({
        kind: "group",
        label: group.label,
        separated: true,
        items: group.devices.map((device) => ({
          label: device.name,
          detail: `${String(device.width)} × ${String(device.height)}`,
          checked: isDevice(size, device),
          onSelect: () => {
            onChange(deviceSize(device));
          },
        })),
      }),
    ),
    {
      label: "Custom…",
      separated: true,
      checked: size.kind === "fixed" && size.name === null,
      onSelect: () => {
        setCustomOpen(true);
      },
    },
    {
      label: "Rotate",
      disabled: size.kind === "fit",
      title: size.kind === "fit" ? "Choose a size to rotate it" : undefined,
      onSelect: () => {
        onChange(rotated(size));
      },
    },
  ];

  return (
    <>
      <button
        ref={button}
        type="button"
        className="design-bar-text-button"
        aria-haspopup="menu"
        aria-expanded={menuOpen}
        aria-label={`Size: ${label.dimensions === null ? label.name : `${label.dimensions}, ${label.name}`}${scaled === null ? "" : `, shown at ${scaled}`}`}
        onClick={() => {
          setMenuOpen((open) => !open);
        }}
      >
        {label.dimensions !== null && <span className="design-size-dimensions">{label.dimensions}</span>}
        {!(compact && label.dimensions !== null) && <span className="design-size-name">{label.name}</span>}
        {scaled !== null && <span className="design-size-scale">{scaled}</span>}
        <Icon name="menu" size={12} />
      </button>
      {menuOpen && (
        <MenuPopup
          label="Size"
          actions={actions}
          anchor={button}
          align="end"
          onDismiss={() => {
            setMenuOpen(false);
          }}
          onCloseAll={() => {
            setMenuOpen(false);
            button.current?.focus();
          }}
        />
      )}
      {customOpen && (
        <CustomSize
          size={size}
          anchor={button}
          onApply={(next) => {
            onChange(next);
            setCustomOpen(false);
          }}
          onClose={() => {
            setCustomOpen(false);
          }}
        />
      )}
    </>
  );
}

/** The Custom… popover: a width and a height in CSS pixels. */
function CustomSize({
  size,
  anchor,
  onApply,
  onClose,
}: {
  size: DesignSize;
  anchor: RefObject<HTMLElement | null>;
  onApply: (size: DesignSize) => void;
  onClose: () => void;
}) {
  const [width, setWidth] = useState(size.kind === "fixed" ? String(size.width) : "1000");
  const [height, setHeight] = useState(size.kind === "fixed" ? String(size.height) : "700");
  const parsed = customSize(Number(width), Number(height));
  const submit = (event: SyntheticEvent) => {
    event.preventDefault();
    if (parsed !== null) onApply(parsed);
  };
  return (
    <DesignPopover label="Custom size" anchor={anchor} onClose={onClose}>
      <form className="design-custom-size" onSubmit={submit}>
        <label>
          <span>Width</span>
          <input
            type="number"
            inputMode="numeric"
            min={customSizeLimits.minimum}
            max={customSizeLimits.maximum}
            value={width}
            autoFocus
            onChange={(event) => {
              setWidth(event.target.value);
            }}
          />
        </label>
        <label>
          <span>Height</span>
          <input
            type="number"
            inputMode="numeric"
            min={customSizeLimits.minimum}
            max={customSizeLimits.maximum}
            value={height}
            onChange={(event) => {
              setHeight(event.target.value);
            }}
          />
        </label>
        <Button
          submit
          size="small"
          variant="prominent"
          disabled={parsed === null}
          title={parsed === null ? `Use whole numbers from ${String(customSizeLimits.minimum)} to ${String(customSizeLimits.maximum)}` : undefined}
        >
          Apply
        </Button>
      </form>
    </DesignPopover>
  );
}
