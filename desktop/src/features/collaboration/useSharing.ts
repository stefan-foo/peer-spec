import { useCallback, useEffect, useState } from "react";

import { entityKeys } from "../../app/entityCache";
import { useEntityRevision } from "../../app/useEntityRevision";
import { useSettingsRevision } from "../../app/useSettingsChanged";
import type { CodeContextStatus, ReplicaStatus, ShareStatus } from "../../generated/bindings";
import {
  collaborationContext,
  collaborationProfile,
  collaborationState,
  replicaStatus,
  saveCollaborationProfile,
  shareStatus,
  suggestedDisplayName,
} from "../../ipc/collaboration";
import { describeFailure, hasHost } from "../../ipc/host";

/** The sharing of one specification as the core reports it: its share when it hosts one, or its replica. */
export interface Sharing {
  /** The specification this reading is for; a reading of another specification is never shown. */
  specificationId: string;
  /** The host's share (active, paused or ended), or `null` if it was never shared. */
  share: ShareStatus | null;
  /** The joined specification's state, or `null` for a local specification. */
  replica: ReplicaStatus | null;
  failure: string | null;
}

/** A reading of a specification's sharing, with a request to read it again after an action. */
export interface SharingReading {
  /** `null` until read, and for no specification. */
  sharing: Sharing | null;
  reload: () => void;
}

/** A replica whose link is still coming up is read again until it settles. */
const linkSettlingMilliseconds = 2000;

/**
 * The sharing of `specificationId`, read again whenever its `ShareChanged` notice arrives, and
 * every couple of seconds while a joined specification's link connects or reconnects (the link
 * state changes without a notice of its own).
 */
export function useSharing(specificationId: string | null): SharingReading {
  const revision = useEntityRevision(entityKeys.sharing(specificationId ?? ""));
  const [reading, setReading] = useState<Sharing | null>(null);
  const [tick, setTick] = useState(0);
  useEffect(() => {
    if (specificationId === null || !hasHost()) return;
    let current = true;
    Promise.all([shareStatus(specificationId), replicaStatus(specificationId)]).then(
      ([share, replica]) => {
        if (current) setReading({ specificationId, share, replica, failure: null });
      },
      (error: unknown) => {
        if (current) {
          setReading({ specificationId, share: null, replica: null, failure: describeFailure(error) });
        }
      },
    );
    return () => {
      current = false;
    };
  }, [specificationId, revision, tick]);
  const settling =
    reading?.replica != null &&
    (reading.replica.link === "Connecting" || typeof reading.replica.link === "object");
  useEffect(() => {
    if (!settling) return;
    const timer = window.setTimeout(() => {
      setTick((count) => count + 1);
    }, linkSettlingMilliseconds);
    return () => {
      window.clearTimeout(timer);
    };
  }, [settling, tick]);
  const reload = useCallback(() => {
    setTick((count) => count + 1);
  }, []);
  return { sharing: reading?.specificationId === specificationId ? reading : null, reload };
}

/**
 * Everyone's code context in `specificationId` (SPEC-009 D16), read again with each `ShareChanged`
 * notice (presence changes publish one). `null` while it is not shared now, not connected, or
 * could not be read: the code context is advisory, so a failed reading shows nothing.
 */
export function useCodeContext(specificationId: string | null): CodeContextStatus | null {
  const revision = useEntityRevision(entityKeys.sharing(specificationId ?? ""));
  const [reading, setReading] = useState<{ id: string; context: CodeContextStatus | null } | null>(null);
  useEffect(() => {
    if (specificationId === null || !hasHost()) return;
    let current = true;
    collaborationContext(specificationId).then(
      (context) => {
        if (current) setReading({ id: specificationId, context });
      },
      () => {
        if (current) setReading({ id: specificationId, context: null });
      },
    );
    return () => {
      current = false;
    };
  }, [specificationId, revision]);
  return reading?.id === specificationId ? reading.context : null;
}

/** Whether the Collaboration capability is on; `null` until the core answered. */
export function useCollaborationEnabled(): boolean | null {
  const revision = useEntityRevision(entityKeys.collaboration);
  const [enabled, setEnabled] = useState<boolean | null>(null);
  useEffect(() => {
    if (!hasHost()) return;
    let current = true;
    collaborationState().then(
      (state) => {
        if (current) setEnabled(state.phase === "EnabledIdle" || state.phase === "Active");
      },
      () => {
        if (current) setEnabled(false);
      },
    );
    return () => {
      current = false;
    };
  }, [revision]);
  return enabled;
}

/** The person's name for shared specifications. */
export interface DisplayName {
  /** The name the person saved; `null` until they chose one. */
  saved: string | null;
  /** What to prefill: the saved name, else the operating-system user, else empty. */
  suggestion: string;
  /** Whether the saved name has been read, so a form prefills once instead of flashing. */
  loaded: boolean;
  /** Saves the name through the core, which validates it; rejects with its message. */
  save: (name: string) => Promise<void>;
}

/** The person's saved name and the suggestion for a person who has not chosen one. */
export function useDisplayName(): DisplayName {
  const revision = useSettingsRevision("Collaboration");
  const [saved, setSaved] = useState<string | null>(null);
  const [suggested, setSuggested] = useState<string | null>(null);
  const [loaded, setLoaded] = useState(false);
  useEffect(() => {
    if (!hasHost()) return;
    let current = true;
    collaborationProfile().then(
      (profile) => {
        if (current) {
          setSaved(profile.display_name);
          setLoaded(true);
        }
      },
      () => {
        if (current) setLoaded(true);
      },
    );
    return () => {
      current = false;
    };
  }, [revision]);
  useEffect(() => {
    if (!hasHost()) return;
    let current = true;
    suggestedDisplayName().then(
      (name) => {
        if (current) setSuggested(name);
      },
      () => undefined,
    );
    return () => {
      current = false;
    };
  }, []);
  const save = useCallback(async (name: string) => {
    await saveCollaborationProfile({ display_name: name });
    setSaved(name);
  }, []);
  return { saved, suggestion: saved ?? suggested ?? "", loaded, save };
}
