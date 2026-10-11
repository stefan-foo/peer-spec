import { type ReactElement, useState } from "react";

import { Button, InfoButton, InlineNotice, PopUpButton } from "../../components";
import type { MemberRole, SharePerson, ShareRequest } from "../../generated/bindings";
import { Avatar } from "./Avatar";
import { canAdmit, memberRoleOptions, nameConflictText, roleExplanation } from "./collaborationModel";

/** The people who have access: the owner, then each person with a role pop-up and Remove. */
export function PeopleWithAccess({
  hostName,
  hostConnected,
  hostOpenFile,
  people,
  busy,
  onRole,
  onRemove,
}: {
  hostName: string;
  hostConnected: boolean;
  hostOpenFile: string | null;
  people: ReadonlyArray<SharePerson>;
  busy: boolean;
  onRole: (person: SharePerson, role: MemberRole) => void;
  onRemove: (person: SharePerson) => void;
}): ReactElement {
  return (
    <section className="share-section" aria-labelledby="share-people-title">
      <h3 id="share-people-title" className="share-section-title">
        People with access
        <InfoButton title="About roles" details={roleExplanation} />
      </h3>
      <ul className="share-people">
        <li className="share-person">
          <Avatar
            entry={{
              key: "self",
              pin: null,
              name: hostName,
              isSelf: true,
              connected: hostConnected,
              openFile: hostOpenFile,
            }}
          />
          <span className="share-person-name">
            {hostName}
            <span className="share-person-detail">You</span>
          </span>
          <span className="share-person-role">Owner</span>
        </li>
        {people.map((person) => (
          <li key={person.pin} className="share-person" data-connected={person.connected || undefined}>
            <Avatar
              entry={{
                key: person.pin,
                pin: person.pin,
                name: person.label,
                isSelf: false,
                connected: person.connected,
                openFile: person.open_file,
              }}
            />
            <span className="share-person-name">
              {person.label}
              <span className="share-person-detail">
                {person.connected
                  ? person.open_file === null
                    ? "Connected"
                    : `Viewing ${person.open_file}`
                  : "Not connected"}
              </span>
            </span>
            <PopUpButton<MemberRole>
              label={`Role of ${person.label}`}
              size="small"
              options={memberRoleOptions}
              value={person.role}
              disabled={busy}
              onChange={(role) => {
                onRole(person, role);
              }}
            />
            <Button
              size="small"
              variant="borderless"
              disabled={busy}
              aria-label={`Remove ${person.label}`}
              onClick={() => {
                onRemove(person);
              }}
            >
              Remove
            </Button>
          </li>
        ))}
      </ul>
      {people.length === 0 && <p className="share-empty">No one else has access yet.</p>}
    </section>
  );
}

/** One first-time device asking to join: the code to compare (Secured), a role, Admit and Decline. */
function RequestRow({
  request,
  busy,
  onShowCode,
  onAdmit,
  onDecline,
}: {
  request: ShareRequest;
  busy: boolean;
  onShowCode: (request: ShareRequest) => Promise<string | null>;
  onAdmit: (request: ShareRequest, role: MemberRole) => void;
  onDecline: (request: ShareRequest) => void;
}): ReactElement {
  const [role, setRole] = useState<MemberRole>("viewer");
  // The code the core returned to this dialog; the status carries it too once it is read again.
  const [shownCode, setShownCode] = useState<string | null>(null);
  const code = request.comparison_code ?? shownCode;
  const admissible = canAdmit({ ...request, comparison_code: code });
  return (
    <li className="share-request">
      <div className="share-request-head">
        <span className="share-person-name">
          {request.label}
          <span className="share-person-detail">
            {request.invited ? "Used an invite link" : "Found you nearby"} · Key {request.fingerprint}
          </span>
        </span>
      </div>
      {request.name_conflict !== null && (
        <InlineNotice severity="warning">{nameConflictText(request.name_conflict)}</InlineNotice>
      )}
      {request.needs_code && (
        <div className="share-code">
          {code === null ? (
            <Button
              size="small"
              disabled={busy}
              onClick={() => {
                void onShowCode(request).then(setShownCode);
              }}
            >
              Show code
            </Button>
          ) : (
            <>
              <span className="share-code-digits" aria-label={`Code ${code}`}>
                {code}
              </span>
              <span className="share-code-question">
                Do these codes match? {request.label} sees the same code.
              </span>
            </>
          )}
        </div>
      )}
      <div className="share-request-actions">
        <PopUpButton<MemberRole>
          label={`Role for ${request.label}`}
          size="small"
          options={memberRoleOptions}
          value={role}
          disabled={busy}
          onChange={setRole}
        />
        <Button
          variant="prominent"
          size="small"
          disabled={busy || !admissible}
          onClick={() => {
            onAdmit(request, role);
          }}
        >
          Admit
        </Button>
        <Button
          size="small"
          disabled={busy}
          onClick={() => {
            onDecline(request);
          }}
        >
          Decline
        </Button>
      </div>
    </li>
  );
}

/** Devices waiting for the host; shown only while there are any. */
export function PendingRequests({
  requests,
  busy,
  onShowCode,
  onAdmit,
  onDecline,
}: {
  requests: ReadonlyArray<ShareRequest>;
  busy: boolean;
  onShowCode: (request: ShareRequest) => Promise<string | null>;
  onAdmit: (request: ShareRequest, role: MemberRole) => void;
  onDecline: (request: ShareRequest) => void;
}): ReactElement | null {
  if (requests.length === 0) return null;
  return (
    <section className="share-section" aria-labelledby="share-requests-title">
      <h3 id="share-requests-title" className="share-section-title">
        Asking to join
      </h3>
      <ul className="share-requests">
        {requests.map((request) => (
          <RequestRow
            key={request.request}
            request={request}
            busy={busy}
            onShowCode={onShowCode}
            onAdmit={onAdmit}
            onDecline={onDecline}
          />
        ))}
      </ul>
    </section>
  );
}
