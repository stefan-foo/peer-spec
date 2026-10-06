import { type ReactElement, useCallback, useEffect, useState } from "react";

import { useSettingsChanged } from "../../app/useSettingsChanged";
import { InlineNotice, SegmentedControl } from "../../components";
import { presentationPreferences, updatePresentationPreferences } from "../../ipc/catalog";
import { describeFailure, hasHost } from "../../ipc/host";
import { useSavedChoice } from "./savedChoice";
import { SettingsRow } from "./SettingsRow";

type TabLayout = "arrows" | "wrap";

const layouts = [
  { value: "arrows", label: "Arrows" },
  { value: "wrap", label: "Wrap" },
] as const satisfies ReadonlyArray<{ value: TabLayout; label: string }>;

const info = {
  title: "About discussion tab layout",
  details:
    "When several discussions share a document block, keep their tabs on one row with arrow buttons, or wrap them into rows. This choice is saved immediately.",
};

function parseLayout(saved: string | undefined): TabLayout | undefined {
  // A file saved before the field existed has none; the core's default is the arrows layout.
  if (saved === undefined) return "arrows";
  return layouts.find((layout) => layout.value === saved)?.value;
}

/**
 * The Discussion tabs section of General: how the tabs of discussions that share a document block
 * behave when they overflow. It saves at once into the presentation preferences, against the values
 * saved at the moment of the change.
 */
export function DiscussionTabsSettings(): ReactElement {
  const [loadFailure, setLoadFailure] = useState<string | null>(null);
  const [reads, setReads] = useState(0);
  // Another window saved the presentation preferences.
  useSettingsChanged(
    "Presentation",
    useCallback(() => {
      setReads((count) => count + 1);
    }, []),
  );
  const choice = useSavedChoice<TabLayout>(async (layout) => {
    await updatePresentationPreferences((saved) => ({ ...saved, inline_discussion_tab_layout: layout }));
  });
  const { load } = choice;

  useEffect(() => {
    if (!hasHost()) return;
    let current = true;
    presentationPreferences()
      .then((saved) => {
        if (!current) return;
        const parsed = parseLayout(saved.inline_discussion_tab_layout);
        if (parsed === undefined) {
          setLoadFailure(
            `The saved tab layout "${String(saved.inline_discussion_tab_layout)}" is not recognised.`,
          );
        } else {
          load(parsed);
        }
      })
      .catch((error: unknown) => {
        if (current) setLoadFailure(describeFailure(error));
      });
    return () => {
      current = false;
    };
  }, [load, reads]);

  return (
    <>
      <div className="settings-heading">
        <h3>Discussion tabs</h3>
      </div>
      <SettingsRow label="When tabs overflow" info={info} status={choice.status} onRetry={choice.retry}>
        <SegmentedControl
          label="When tabs overflow"
          segments={layouts}
          value={choice.value}
          disabled={choice.busy}
          onChange={choice.choose}
        />
      </SettingsRow>
      {loadFailure !== null && <InlineNotice>{loadFailure}</InlineNotice>}
    </>
  );
}
