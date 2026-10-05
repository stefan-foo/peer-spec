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

import { useWorkbenchData } from "../../app/workbenchData";
import type { AgentConfiguration, AgentSetup } from "../../generated/bindings";
import { agentConfiguration, discoverAgent } from "../../ipc/composer";
import { describeFailure, failureCode } from "../../ipc/host";
import { cancelOperation, newOperationId } from "../../ipc/projects";

/** What the composers share about the provider: its Settings defaults and the models it advertises. */
export interface AgentModelsState {
  /** The saved provider selection (the Settings defaults); `undefined` until read, `null` when none is saved. */
  configuration: AgentConfiguration | null | undefined;
  /** The result of the last discovery; `null` until the person asks for the models. */
  setup: AgentSetup | null;
  discovering: boolean;
  failure: string | null;
  /** Counts finished discoveries, so a composer reads the core's answer again after each. */
  revision: number;
  /** Asks the provider for its models. It starts only the provider's metadata discovery, never a turn. */
  discover: () => void;
}

const AgentModelsContext = createContext<AgentModelsState | null>(null);

/**
 * Owns the provider facts every composer of the window shows (SPEC-008 T3.2). Reading the saved
 * selection starts nothing. Model discovery starts the provider's metadata discovery, so it
 * happens only when the person asks (Choose model, Refresh models), never because a view rendered
 * (REQ-057.5); the core caches the result and `composer_state` then judges the selected model.
 */
export function AgentModelsProvider({ children }: { children: ReactNode }) {
  const { ready } = useWorkbenchData();
  const [configuration, setConfiguration] = useState<AgentConfiguration | null | undefined>(undefined);
  const [setup, setSetup] = useState<AgentSetup | null>(null);
  const [discovering, setDiscovering] = useState(false);
  const [failure, setFailure] = useState<string | null>(null);
  const [revision, setRevision] = useState(0);
  const operation = useRef<string | null>(null);

  useEffect(() => {
    if (!ready) return;
    let current = true;
    agentConfiguration().then(
      (saved) => {
        if (current) setConfiguration(saved);
      },
      (error: unknown) => {
        if (current) {
          setConfiguration(null);
          setFailure(`The provider settings could not be read: ${describeFailure(error)}`);
        }
      },
    );
    return () => {
      current = false;
    };
  }, [ready]);

  // A discovery still running when the window goes is cancelled, so the provider child ends with it.
  useEffect(
    () => () => {
      if (operation.current !== null) void cancelOperation(operation.current).catch(() => undefined);
    },
    [],
  );

  const discover = useCallback(() => {
    if (operation.current !== null) return;
    const id = newOperationId();
    operation.current = id;
    setDiscovering(true);
    setFailure(null);
    discoverAgent(id).then(
      (result) => {
        operation.current = null;
        setDiscovering(false);
        setSetup(result);
        if (!result.available) {
          setFailure(result.diagnostic ?? "Codex is unavailable.");
        }
        setRevision((count) => count + 1);
      },
      (error: unknown) => {
        operation.current = null;
        setDiscovering(false);
        if (failureCode(error) !== "cancelled") {
          setFailure(`Models could not be loaded: ${describeFailure(error)}`);
        }
        setRevision((count) => count + 1);
      },
    );
  }, []);

  const value = useMemo<AgentModelsState>(
    () => ({ configuration, setup, discovering, failure, revision, discover }),
    [configuration, setup, discovering, failure, revision, discover],
  );
  return <AgentModelsContext.Provider value={value}>{children}</AgentModelsContext.Provider>;
}

/** The window's provider facts; use inside an {@link AgentModelsProvider}. */
export function useAgentModels(): AgentModelsState {
  const state = useContext(AgentModelsContext);
  if (state === null) throw new Error("useAgentModels needs an AgentModelsProvider");
  return state;
}
