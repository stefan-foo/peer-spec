import { PopUpButton, type PopUpOption } from "../../components";
import type { SpecificationChoice } from "./homeModel";

/** The chip's value while no specification is chosen; never a specification id. */
const noSpecification = "";

/**
 * The specification a Home discussion starts in: a compact pop-up over the open projects'
 * specifications, in the sidebar's order. Without a choice it asks for one.
 */
export function SpecificationChip({
  choices,
  value,
  loading,
  onChange,
}: {
  choices: ReadonlyArray<SpecificationChoice>;
  value: string | null;
  loading: boolean;
  onChange: (specificationId: string) => void;
}) {
  const options: PopUpOption<string>[] = [
    ...(value === null
      ? [
          {
            value: noSpecification,
            label: loading ? "Loading specifications…" : "Choose a specification",
            disabled: true,
          },
        ]
      : []),
    ...choices.map((choice) => ({ value: choice.id, label: choice.label, disabled: choice.disabled })),
  ];
  return (
    <div className="home-chip">
      <span aria-hidden="true">In</span>
      <PopUpButton<string>
        label="Specification"
        size="small"
        options={options}
        value={value ?? noSpecification}
        disabled={choices.length === 0}
        onChange={(id) => {
          if (id !== noSpecification) onChange(id);
        }}
      />
    </div>
  );
}
