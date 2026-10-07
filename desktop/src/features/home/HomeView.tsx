import { useEffect } from "react";

import { runAppCommand } from "../../app/appCommands";
import { Button, Icon, InlineNotice } from "../../components";
import type { SubmitReceipt } from "../../generated/bindings";
import { Composer } from "../composer/Composer";
import { canAddSpecification } from "../projects/treeModel";
import { useCatalog } from "../projects/useCatalog";
import { useHome } from "./HomeState";
import { chosenSpecification, specificationChoices } from "./homeModel";
import { SpecificationChip } from "./SpecificationChip";

import "./home.css";

/**
 * Home (`discussions-direction.md` item 1), the content shown while no specification is selected:
 * a composer that starts a specification-wide discussion in the specification its chip names,
 * and New specification. Enter (or Send) posts through the composer's usual path
 * (`submit_and_act`, with its mode and model controls), then `onStarted` opens the new discussion
 * in its specification. The list of discussions across specifications ("Needs attention", recent)
 * belongs here once the core offers a query across specifications (SPEC-014); none is built from
 * per-specification lists here.
 */
export function HomeView({
  onStarted,
}: {
  /** The first message was recorded: show `specificationId` and open the discussion. */
  onStarted: (specificationId: string, conversationId: string) => void;
}) {
  const home = useHome();
  const catalog = useCatalog("");
  const choices = specificationChoices(catalog.presentation);
  const specificationId = chosenSpecification(choices, home.chosen, home.lastViewed);
  const composer = specificationId === null ? undefined : home.composerOf(specificationId);
  const { startComposer } = home;

  useEffect(() => {
    if (specificationId !== null) startComposer(specificationId);
  }, [specificationId, startComposer]);

  return (
    <main className="reader home" aria-label="Home">
      <section className="home-start" aria-labelledby="home-title">
        <h1 id="home-title" className="home-title">
          Start a discussion
        </h1>
        <SpecificationChip
          choices={choices}
          value={specificationId}
          loading={catalog.presentation === null}
          onChange={home.choose}
        />
        {catalog.catalogFailure !== null && (
          <InlineNotice title="Couldn’t load specifications">{catalog.catalogFailure}</InlineNotice>
        )}
        {composer?.kind === "failed" && <InlineNotice>{composer.failure}</InlineNotice>}
        {composer?.kind === "ready" && specificationId !== null && (
          <Composer
            key={composer.draft.id}
            draft={composer.draft}
            presentation="pane"
            placeholder="Start a discussion…"
            focusRequest={1}
            onPosted={(receipt: SubmitReceipt) => {
              onStarted(specificationId, receipt.conversation_id);
            }}
          />
        )}
        <div className="home-actions">
          <Button
            size="small"
            disabled={!canAddSpecification(catalog.presentation)}
            title="Add a specification folder to a project"
            onClick={() => {
              runAppCommand("add_specification");
            }}
          >
            <Icon name="add" size={12} />
            New specification…
          </Button>
        </div>
      </section>
    </main>
  );
}
