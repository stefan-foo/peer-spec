import { useState } from "react";

import { Button, ModalDialog, SelectableList } from "../../components";
import { ListRow } from "../../components/SelectableList";

/** The file name of `path`, and the folder it is in ("" at the specification's top). */
function parts(path: string): { name: string; folder: string } {
  const slash = path.lastIndexOf("/");
  return slash < 0
    ? { name: path, folder: "" }
    : { name: path.slice(slash + 1), folder: path.slice(0, slash + 1) };
}

/**
 * Add ▸ Existing HTML file… (SPEC-024 REQ-237.1, .4): the sheet that lists the specification's
 * designs not yet on the canvas; Add (Return, or a double click on a row) puts the chosen one on the
 * canvas as a new screen.
 */
export function ExistingScreenDialog({
  designs,
  onAdd,
  onCancel,
}: {
  /** The designs to choose from, specification-relative, in the inventory's order. */
  designs: readonly string[];
  onAdd: (file: string) => void;
  onCancel: () => void;
}) {
  const [chosen, setChosen] = useState<string | undefined>(designs[0]);
  const add = () => {
    if (chosen !== undefined) onAdd(chosen);
  };
  return (
    <ModalDialog
      title="Add an existing screen"
      onCancel={onCancel}
      dismissOnOutsidePress
      className="canvas-existing-dialog"
    >
      <form
        className="dialog-form"
        onSubmit={(event) => {
          event.preventDefault();
          add();
        }}
      >
        <div className="canvas-existing-list">
          <SelectableList
            label="Designs"
            items={designs}
            getId={(path) => path}
            selectedId={chosen}
            onSelect={setChosen}
            renderItem={(path) => {
              const { name, folder } = parts(path);
              return <ListRow title={name} {...(folder === "" ? {} : { subtitle: folder })} />;
            }}
          />
        </div>
        <div className="dialog-actions">
          <Button onClick={onCancel}>Cancel</Button>
          <Button variant="prominent" submit disabled={chosen === undefined}>
            Add
          </Button>
        </div>
      </form>
    </ModalDialog>
  );
}
