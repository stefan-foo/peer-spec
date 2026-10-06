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

import { useSettingsChanged } from "../../app/useSettingsChanged";
import { useWorkbenchData } from "../../app/workbenchData";
import type { AgentConfiguration, AgentSetup, AgentSwitches } from "../../generated/bindings";
import { agentSwitches } from "../../ipc/agentSettings";
import { agentConfiguration, discoverAgent } from "../../ipc/composer";
import { describeFailure, failureCode } from "../../ipc/host";
import { cancelOperation, newOperationId } from "../../ipc/projects";

/** The core's refusal to start agent turns, as an interface shows it. */
export interface ProviderRefusal {
  code: string;
  /** The core's own text; it names the setup the provider needs. */
  message: string;
}

/** What the composers share about the provider: its Settings defaults and the models it advertises. */
export interface AgentModelsState {
  /**
   * The saved provider selection (the Settings defaults); `undefined` until read (and when it could
   * not be read, which `failure` then explains), `null` when none is saved.
   */
  configuration: AgentConfiguration | null | undefined;
  /**
   * The saved provider switches (integrations and diagnostics), which exist without a saved model;
   * `undefined` until read.
   */
  switches: AgentSwitches | undefined;
  /** The result of the last discovery; `null` until the person asks for the models. */
  setup: AgentSetup | null;
  discovering: boolean;
  failure: string | null;
  /** Counts finished discoveries and saved selections, so a composer reads the core's answer again after each. */
  revision: number;
  /** When the last discovery finished; `null` until one did. */
  discoveredAt: Date | null;
  /**
   * The core's typed refusal to start agent turns on this computer (`provider_setup_required`), as
   * last seen by a discovery or a save; `null` when none was seen. It is the core's text, never an
   * operating-system check in the interface.
   */
  refusal: ProviderRefusal | null;
  /** Asks the provider for its models. It starts only the provider's metadata discovery, never a turn. */
  discover: () => void;
  /** Stops a running discovery. */
  cancelDiscovery: () => void;
  /** Adopts the selection Settings saved, so every composer judges the new defaults. */
  configurationSaved: (saved: AgentConfiguration) => void;
  /** Adopts the switches Settings saved. */
  switchesSaved: (saved: AgentSwitches) => void;
  /** Records the typed refusal of a failed command, when it is one; any other failure is the caller's to show. */
  noteFailure: (error: unknown) => void;
}

const AgentModelsContext = createContext<AgentModelsState | null>(null);

/**
 * Owns the provider facts every composer of the window shows (SPEC-008 T3.2). Reading the saved
 * selection starts nothing. Model discovery starts the provider's metadata discovery, so it
 * happens only when the person asks (Choose model, Refresh models), never because a view rendered
 * (REQ-057.5); the core caches the result and `composer_state` then judges the selected model.
 * Settings (S6, S7) shares this state: it shows the same models and saves the same selection.
 */
export function AgentModelsProvider({ children }: { children: ReactNode }) {
  const { ready } = useWorkbenchData();
  const [configuration, setConfiguration] = useState<AgentConfiguration | null | undefined>(undefined);
  const [switches, setSwitches] = useState<AgentSwitches | undefined>(undefined);
  const [reads, setReads] = useState(0);
  const [setup, setSetup] = useState<AgentSetup | null>(null);
  const [discovering, setDiscovering] = useState(false);
  const [failure, setFailure] = useState<string | null>(null);
  const [revision, setRevision] = useState(0);
  const [discoveredAt, setDiscoveredAt] = useState<Date | null>(null);
  const [refusal, setRefusal] = useState<ProviderRefusal | null>(null);
  const operation = useRef<string | null>(null);

  useEffect(() => {
    if (!ready) return;
    let current = true;
    Promise.all([agentConfiguration(), agentSwitches()]).then(
      ([saved, savedSwitches]) => {
        if (!current) return;
        setConfiguration(saved);
        setSwitches(savedSwitches);
        // Composers judge the selection again; the first read happens before any of them asks.
        if (reads > 0) setRevision((count) => count + 1);
      },
      (error: unknown) => {
        if (current) {
          setFailure(`The provider settings could not be read: ${describeFailure(error)}`);
        }
      },
    );
    return () => {
      current = false;
    };
  }, [ready, reads]);

  // Another window saved the provider selection or the switches.
  useSettingsChanged("Agent", () => {
    setReads((count) => count + 1);
  });

  // A discovery still running when the window goes is cancelled, so the provider child ends with it.
  useEffect(
    () => () => {
      if (operation.current !== null) void cancelOperation(operation.current).catch(() => undefined);
    },
    [],
  );

  const noteFailure = useCallback((error: unknown) => {
    if (failureCode(error) === "provider_setup_required") {
      setRefusal({ code: "provider_setup_required", message: describeFailure(error) });
    }
  }, []);

  const configurationSaved = useCallback((saved: AgentConfiguration) => {
    setConfiguration(saved);
    setRevision((count) => count + 1);
  }, []);

  const switchesSaved = useCallback((saved: AgentSwitches) => {
    setSwitches(saved);
    setConfiguration((current) =>
      current === null || current === undefined ? current : { ...current, ...saved },
    );
    setRevision((count) => count + 1);
  }, []);

  const cancelDiscovery = useCallback(() => {
    if (operation.current !== null) void cancelOperation(operation.current).catch(() => undefined);
  }, []);

  const discover = useCallback(() => {
    if (operation.current !== null) return;
    const id = newOperationId();
    operation.current = id;
    setDiscovering(true);
    setFailure(null);
    // Refreshing checks again; the next refused turn or save records a refusal anew.
    setRefusal(null);
    discoverAgent(id).then(
      (result) => {
        operation.current = null;
        setDiscovering(false);
        setSetup(result);
        setDiscoveredAt(new Date());
        if (!result.available) {
          setFailure(result.diagnostic ?? "Codex is unavailable.");
        }
        setRevision((count) => count + 1);
      },
      (error: unknown) => {
        operation.current = null;
        setDiscovering(false);
        if (failureCode(error) !== "cancelled") {
          noteFailure(error);
          setFailure(`Models could not be loaded: ${describeFailure(error)}`);
        }
        setRevision((count) => count + 1);
      },
    );
  }, [noteFailure]);

  const value = useMemo<AgentModelsState>(
    () => ({
      configuration,
      switches,
      setup,
      discovering,
      failure,
      revision,
      discoveredAt,
      refusal,
      discover,
      cancelDiscovery,
      configurationSaved,
      switchesSaved,
      noteFailure,
    }),
    [
      configuration,
      switches,
      setup,
      discovering,
      failure,
      revision,
      discoveredAt,
      refusal,
      discover,
      cancelDiscovery,
      configurationSaved,
      switchesSaved,
      noteFailure,
    ],
  );
  return <AgentModelsContext.Provider value={value}>{children}</AgentModelsContext.Provider>;
}

/** The window's provider facts; use inside an {@link AgentModelsProvider}. */
export function useAgentModels(): AgentModelsState {
  const state = useContext(AgentModelsContext);
  if (state === null) throw new Error("useAgentModels needs an AgentModelsProvider");
  return state;
}
