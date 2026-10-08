import { runAppCommand } from "../../app/appCommands";
import { Button, Icon, InlineNotice } from "../../components";
import type { WaitingDiscussion } from "../../ipc/discussions";
import { canAddSpecification } from "../projects/treeModel";
import { useCatalog } from "../projects/useCatalog";
import { useHome } from "./HomeState";
import { waitingStrip } from "./homeModel";
import { WaitingStrip } from "./WaitingStrip";

import "./home.css";

/**
 * Home, the content shown while no specification is selected (SPEC-014 D6): a calm column with
 * New specification… and "Waiting for you", the discussions across specifications that need the
 * person. A discussion starts inside a specification, so Home has no composer. Selecting a waiting
 * discussion calls `onOpen`, which shows it where it lives. With nothing waiting the strip is not
 * drawn at all.
 */
export function HomeView({ onOpen }: { onOpen: (item: WaitingDiscussion) => void }) {
  const home = useHome();
  const catalog = useCatalog("");
  const strip = waitingStrip(home.waiting.items, home.waiting.count, home.waitingExpanded);
  return (
    <main className="reader home" aria-label="Home">
      <div className="home-column">
        <div className="home-heading">
          <h1 className="home-title">Home</h1>
          <Button
            size="small"
            variant="borderless"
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
        {catalog.catalogFailure !== null && (
          <InlineNotice title="Couldn’t load specifications">{catalog.catalogFailure}</InlineNotice>
        )}
        {home.waiting.failure !== null && (
          <InlineNotice title="Couldn’t load waiting discussions">{home.waiting.failure}</InlineNotice>
        )}
        {strip !== null && (
          <WaitingStrip
            strip={strip}
            count={home.waiting.count}
            expanded={home.waitingExpanded}
            onToggleExpanded={() => {
              home.setWaitingExpanded(!home.waitingExpanded);
            }}
            onOpen={onOpen}
          />
        )}
        {home.waitingExpanded && home.waiting.more && (
          <Button size="small" variant="borderless" onClick={home.waiting.showMore}>
            Show more discussions
          </Button>
        )}
      </div>
    </main>
  );
}
