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

import { entityKeys } from "../../app/entityCache";
import { useEntityRevision } from "../../app/useEntityRevision";
import { useSettingsRevision } from "../../app/useSettingsChanged";
import { useWorkbenchData } from "../../app/workbenchData";
import type { AgentConfiguration, AgentSetup, ModelPickerState } from "../../generated/bindings";
import { agentSwitches, codexSettings, modelPickerState } from "../../ipc/agentSettings";
import { agentConfiguration, discoverAgent, latestAgentSetup } from "../../ipc/composer";
import { describeFailure, failureCode } from "../../ipc/host";
import { cancelOperation, newOperationId } from "../../ipc/projects";
import { type ProviderSwitches, providerSwitches } from "../settings/agentChoice";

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
   * The saved switches (Codex's integrations and the shared diagnostics switch), which exist
   * without a saved model; `undefined` until read.
   */
  switches: ProviderSwitches | undefined;
  /** The result of the last discovery; `null` until the launch's discovery (or one the person asked for) settled. */
  setup: AgentSetup | null;
  /**
   * Core-filtered picker choices and Advanced rows; `null` until the first snapshot is read.
   */
  pickable: ModelPickerState | null;
  /** Reloads core picker state after an immediate visibility save. */
  refreshPickable: () => Promise<void>;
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
  configurationSaved: (saved: AgentConfiguration | null) => void;
  /** Adopts the switches Settings saved; the others keep their value. */
  switchesSaved: (saved: Partial<ProviderSwitches>) => void;
  /** Records the typed refusal of a failed command, when it is one; any other failure is the caller's to show. */
  noteFailure: (error: unknown) => void;
}

const AgentModelsContext = createContext<AgentModelsState | null>(null);

/**
 * Owns the provider facts every composer of the window shows (SPEC-008 T3.2). Reading the saved
 * selection starts nothing. The launch starts the provider's model discovery (SPEC-014 D12, which
 * overrides REQ-057.5 here): the window adopts that discovery's result, waiting while it runs,
 * and never starts one because a view rendered; Refresh models (and Choose model, when the launch
 * produced nothing) asks again. The core caches every result and `composer_state` then judges the
 * selected model. Settings (S6, S7) shares this state: it shows the same models and saves the
 * same selection. Whenever the core announces a changed setup (a discovery, Check again or a
 * sign-in in any window), every window adopts it; an unchanged setup is not adopted again, so
 * composers do not judge their selection again for nothing.
 */
export function AgentModelsProvider({ children }: { children: ReactNode }) {
  const { ready } = useWorkbenchData();
  const [configuration, setConfiguration] = useState<AgentConfiguration | null | undefined>(undefined);
  const [switches, setSwitches] = useState<ProviderSwitches | undefined>(undefined);
  const [pickable, setPickable] = useState<ModelPickerState | null>(null);
  // Another window saved the provider selection or the switches.
  const settingsRevision = useSettingsRevision("Agent");
  // The core changed the latest setup (any window's discovery, Check again or sign-in).
  const setupRevision = useEntityRevision(entityKeys.agentSetup);
  const [setup, setSetup] = useState<AgentSetup | null>(null);
  // The setup this window shows, to leave an announced setup that equals it alone.
  const held = useRef<AgentSetup | null>(null);
  const [discovering, setDiscovering] = useState(false);
  // The launch's discovery is being adopted (D12); composers show it as loading models.
  const [adopting, setAdopting] = useState(true);
  const [failure, setFailure] = useState<string | null>(null);
  const [revision, setRevision] = useState(0);
  const [discoveredAt, setDiscoveredAt] = useState<Date | null>(null);
  const [refusal, setRefusal] = useState<ProviderRefusal | null>(null);
  const operation = useRef<string | null>(null);
  // Counts discoveries this window asked for, so an adopted launch result never replaces a newer one.
  const asked = useRef(0);

  useEffect(() => {
    if (!ready) return;
    let current = true;
    Promise.all([agentConfiguration(), agentSwitches(), codexSettings()]).then(
      ([saved, shared, codex]) => {
        if (!current) return;
        setConfiguration(saved);
        setSwitches(providerSwitches(shared, codex));
        // Composers judge the selection again; the first read happens before any of them asks.
        if (settingsRevision > 0) setRevision((count) => count + 1);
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
  }, [ready, settingsRevision]);

  // A discovery still running when the window goes is cancelled, so the provider child ends with it.
  useEffect(
    () => () => {
      if (operation.current !== null) void cancelOperation(operation.current).catch(() => undefined);
    },
    [],
  );

  const settled = useCallback((result: AgentSetup) => {
    held.current = result;
    setSetup(result);
    setDiscoveredAt(new Date());
    // A turned-off Codex is not a failure: Settings says it is off and the composer explains.
    const codexOff = result.providers.some((status) => status.provider === "codex" && !status.enabled);
    setFailure(result.available || codexOff ? null : (result.diagnostic ?? "The agent is unavailable."));
    setRevision((count) => count + 1);
  }, []);

  // Adopts the launch's discovery (D12): the core waits for it while it runs and starts nothing.
  useEffect(() => {
    if (!ready) return;
    let current = true;
    const before = asked.current;
    latestAgentSetup().then(
      (result) => {
        if (!current) return;
        setAdopting(false);
        if (result !== null && asked.current === before) settled(result);
      },
      (error: unknown) => {
        if (!current) return;
        setAdopting(false);
        if (asked.current === before) {
          setFailure(`Models could not be loaded: ${describeFailure(error)}`);
        }
      },
    );
    return () => {
      current = false;
    };
  }, [ready, settled]);

  const noteFailure = useCallback((error: unknown) => {
    if (failureCode(error) === "provider_setup_required") {
      setRefusal({ code: "provider_setup_required", message: describeFailure(error) });
    }
  }, []);

  const configurationSaved = useCallback((saved: AgentConfiguration | null) => {
    setConfiguration(saved);
    setRevision((count) => count + 1);
  }, []);

  const switchesSaved = useCallback((saved: Partial<ProviderSwitches>) => {
    setSwitches((current) => (current === undefined ? current : { ...current, ...saved }));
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
    asked.current += 1;
    setDiscovering(true);
    setFailure(null);
    // Refreshing checks again; the next refused turn or save records a refusal anew.
    setRefusal(null);
    discoverAgent(id).then(
      (result) => {
        operation.current = null;
        setDiscovering(false);
        settled(result);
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
  }, [noteFailure, settled]);

  // Adopts a setup the core announced, unless it equals the one shown.
  useEffect(() => {
    if (!ready || setupRevision === 0) return;
    let current = true;
    latestAgentSetup().then(
      (result) => {
        if (!current || result === null) return;
        if (held.current !== null && JSON.stringify(held.current) === JSON.stringify(result)) return;
        settled(result);
      },
      (error: unknown) => {
        if (current) setFailure(`Models could not be loaded: ${describeFailure(error)}`);
      },
    );
    return () => {
      current = false;
    };
  }, [ready, setupRevision, settled]);

  const refreshPickable = useCallback(async (): Promise<void> => {
    try {
      setPickable(await modelPickerState());
    } catch (error: unknown) {
      setPickable(null);
      throw error;
    }
  }, []);

  useEffect(() => {
    if (!ready) return;
    let current = true;
    modelPickerState().then(
      (state) => {
        if (current) setPickable(state);
      },
      (error: unknown) => {
        if (current) {
          setPickable(null);
          setFailure(`Picker choices could not be read: ${describeFailure(error)}`);
        }
      },
    );
    return () => {
      current = false;
    };
  }, [ready, revision, settingsRevision]);

  const value = useMemo<AgentModelsState>(
    () => ({
      configuration,
      switches,
      setup,
      pickable,
      refreshPickable,
      discovering: discovering || (ready && adopting),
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
      pickable,
      refreshPickable,
      discovering,
      adopting,
      ready,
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
