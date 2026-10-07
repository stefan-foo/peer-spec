import {
  type ReactNode,
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react";

import type { Draft } from "../../generated/bindings";
import { startChatDraft } from "../../ipc/composer";
import { describeFailure } from "../../ipc/host";
import { useComposerRegistry } from "../composer/ComposerSessions";

/** Home's composer of one specification: its unposted global discussion, or why it could not start. */
export type HomeComposer = { kind: "ready"; draft: Draft } | { kind: "failed"; failure: string };

/** What Home keeps while it is not shown. */
export interface HomeState {
  /** The specification the person chose in the chip, or `null` before any choice. */
  chosen: string | null;
  choose: (specificationId: string) => void;
  /** The specification most recently shown in this window. */
  lastViewed: string | null;
  /** The composer of `specificationId`, once started; `undefined` while it starts. */
  composerOf: (specificationId: string) => HomeComposer | undefined;
  /** Starts the composer of `specificationId` unless it exists or is starting. */
  startComposer: (specificationId: string) => void;
}

const HomeContext = createContext<HomeState | null>(null);

/**
 * Home's state for the window's lifetime, so navigating to a specification and back keeps the
 * chip's choice and every unsent text. Each specification has its own Home composer: an unposted
 * specification-wide discussion started with the core's `start_chat_draft` (saved by the core once
 * it has text, so it also appears in that specification's list and survives a restart there).
 * Switching the chip shows the other specification's composer and leaves this one's text in
 * place. When a Home composer posts its first message, wherever it was shown, it became a
 * discussion and Home starts a fresh composer for that specification next time.
 * `viewedSpecificationId` is the specification the window shows now, or `null`.
 */
export function HomeProvider({
  viewedSpecificationId,
  children,
}: {
  viewedSpecificationId: string | null;
  children: ReactNode;
}) {
  const [chosen, setChosen] = useState<string | null>(null);
  const [lastViewed, setLastViewed] = useState<string | null>(viewedSpecificationId);
  if (viewedSpecificationId !== null && viewedSpecificationId !== lastViewed) {
    setLastViewed(viewedSpecificationId);
  }
  const [composers, setComposers] = useState<ReadonlyMap<string, HomeComposer>>(new Map());
  const starting = useRef(new Set<string>());
  const registry = useComposerRegistry();

  const startComposer = useCallback(
    (specificationId: string) => {
      if (composers.has(specificationId) || starting.current.has(specificationId)) return;
      starting.current.add(specificationId);
      const settle = (composer: HomeComposer) => {
        starting.current.delete(specificationId);
        setComposers((current) => new Map(current).set(specificationId, composer));
      };
      startChatDraft(specificationId, crypto.randomUUID()).then(
        (draft) => {
          settle({ kind: "ready", draft });
        },
        (error: unknown) => {
          settle({
            kind: "failed",
            failure: `A new discussion could not be started: ${describeFailure(error)}`,
          });
        },
      );
    },
    [composers],
  );

  // A Home composer that posted its first message is a discussion now; forget it.
  useEffect(
    () =>
      registry.observePosted((draftId) => {
        setComposers((current) => {
          const entry = [...current].find(
            ([, composer]) => composer.kind === "ready" && composer.draft.id === draftId,
          );
          if (entry === undefined) return current;
          const next = new Map(current);
          next.delete(entry[0]);
          return next;
        });
      }),
    [registry],
  );

  const value = useMemo<HomeState>(
    () => ({
      chosen,
      choose: setChosen,
      lastViewed,
      composerOf: (specificationId) => composers.get(specificationId),
      startComposer,
    }),
    [chosen, lastViewed, composers, startComposer],
  );
  return <HomeContext.Provider value={value}>{children}</HomeContext.Provider>;
}

/** Home's state; use inside a {@link HomeProvider}. */
export function useHome(): HomeState {
  const state = useContext(HomeContext);
  if (state === null) throw new Error("useHome needs a HomeProvider");
  return state;
}
