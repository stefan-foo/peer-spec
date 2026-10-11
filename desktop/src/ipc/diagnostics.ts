import type { DiagnosticsExport } from "../generated/bindings";
import { call } from "./host";

/** `export_diagnostics`: writes a redacted diagnostics bundle under the data directory. */
export function exportDiagnostics(): Promise<DiagnosticsExport> {
  return call("export_diagnostics");
}

/** `reveal_diagnostics_export`: shows a bundle `exportDiagnostics` wrote in the file manager. */
export function revealDiagnosticsExport(path: string): Promise<void> {
  return call("reveal_diagnostics_export", { path });
}
