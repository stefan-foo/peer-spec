import { useState } from "react";

import { Button, InlineNotice } from "../../components";
import { nearbyDetail } from "../collaboration/collaborationModel";
import { JoinDialog } from "../collaboration/JoinDialog";
import { useNearbyShares } from "../collaboration/useNearbyShares";
import { useCollaborationEnabled } from "../collaboration/useSharing";
import { HomeSection } from "./HomeSection";

/**
 * Shared with you (REQ-096.1): the specifications people on this network share, found while
 * Home is shown and Collaboration is on, each with Join, which runs the join in the Join dialog
 * (the code to compare, the host's admission) and opens the specification. Nothing is drawn, and
 * nothing is searched, while Collaboration is off or nothing was found. The dialog runs its own
 * search, so Home's pauses while it is open. The listings are untrusted until pairing proves the host.
 */
export function SharedWithYouSection({
  onJoined,
}: {
  /** The join completed: the specification now exists in the catalog. */
  onJoined: (specificationId: string) => void;
}) {
  const enabled = useCollaborationEnabled() === true;
  const [joining, setJoining] = useState<string | null>(null);
  const nearby = useNearbyShares(enabled && joining === null);
  if (!enabled) return null;
  const close = () => {
    setJoining(null);
  };
  return (
    <>
      {(nearby.shares.length > 0 || nearby.failure !== null) && (
        <HomeSection
          title="Shared with you"
          notice={nearby.failure === null ? undefined : <InlineNotice>{nearby.failure}</InlineNotice>}
        >
          {nearby.shares.map((share) => (
            <li key={share.session} className="home-row">
              <div className="home-row-line">
                <span className="home-row-main">
                  <span className="home-row-title" title={share.title}>
                    {share.title}
                  </span>
                  <span className="home-row-caption">
                    {nearbyDetail(share.host_name, share.join_mode, share.known_host)}
                  </span>
                </span>
                <Button
                  size="small"
                  aria-label={`Join ${share.title}`}
                  onClick={() => {
                    setJoining(share.session);
                  }}
                >
                  Join
                </Button>
              </div>
            </li>
          ))}
        </HomeSection>
      )}
      {joining !== null && (
        <JoinDialog
          nearbySession={joining}
          onClose={close}
          onJoined={(specificationId) => {
            close();
            onJoined(specificationId);
          }}
        />
      )}
    </>
  );
}
