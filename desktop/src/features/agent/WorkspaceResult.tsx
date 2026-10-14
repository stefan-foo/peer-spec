import type { ReactElement } from "react";

import { Icon, InlineNotice } from "../../components";
import type { AgentRun } from "../../generated/bindings";
import { notIncludedHeading, workspaceResult } from "./workspaceFiles";

/**
 * What the turn's copy of the specification left out of the suggestion, listed compactly under the
 * work line (SPEC-016 REQ-107.4): files the core did not collect, with the reason, files discarded
 * before the turn, and notices about the copy itself. Nothing is shown for a turn that left
 * nothing out.
 */
export function WorkspaceResult({ run }: { run: AgentRun }): ReactElement | null {
  const result = workspaceResult(run);
  if (result === null) return null;
  return (
    <>
      {result.notices.map((notice) => (
        <InlineNotice key={notice.text} severity={notice.severity}>
          {notice.text}
        </InlineNotice>
      ))}
      {result.files.length > 0 && (
        <div className="agent-work-line">
          <details>
            <summary>
              <span className="agent-work-chevron" aria-hidden="true">
                <Icon name="disclosure" size={11} />
              </span>
              {`${notIncludedHeading} · ${String(result.files.length)}`}
            </summary>
            <ol>
              {result.files.map((file) => (
                <li key={`${file.path}/${file.reason}`}>
                  <code>{file.path}</code>
                  <small>{file.reason}</small>
                </li>
              ))}
            </ol>
          </details>
        </div>
      )}
    </>
  );
}
