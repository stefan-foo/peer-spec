import { type ReactElement, useEffect, useRef, useState } from "react";

import { Button, InfoButton, InlineNotice, PopUpButton, useSecondClock } from "../../components";
import type { MemberRole, PresenceStatus, SharePerson, ShareRequest } from "../../generated/bindings";
import { Avatar } from "./Avatar";
import { memberRoleOptions, nameConflictText, roleExplanation } from "./collaborationModel";
import { defaultAdmitRole, requestAdmission, requestAge, requestDetail } from "./joinRequestModel";
import { presentPerson } from "./presenceModel";

/**
 * The people who have access: the owner, then each person with a role pop-up and Remove. Who is
 * connected comes from `presence` (SPEC-018 §7.7), not from the share's status.
 */
export function PeopleWithAccess({
  hostName,
  hostConnected,
  people,
  presence,
  busy,
  onRole,
  onRemove,
}: {
  hostName: string;
  hostConnected: boolean;
  people: ReadonlyArray<SharePerson>;
  presence: PresenceStatus | null;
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
              openFile: null,
            }}
          />
          <span className="share-person-name">
            {hostName}
            <span className="share-person-detail">You</span>
          </span>
          <span className="share-person-role">Owner</span>
        </li>
        {people.map((person) => {
          const present = presentPerson(presence, { isSelf: false, pin: person.pin });
          const connected = present !== null;
          return (
            <li key={person.pin} className="share-person" data-connected={connected || undefined}>
              <Avatar
                entry={{
                  key: person.pin,
                  pin: person.pin,
                  name: person.label,
                  isSelf: false,
                  connected,
                  openFile: present?.open_file ?? null,
                }}
              />
              <span className="share-person-name">
                {person.label}
                <span className="share-person-detail">{connected ? "Connected" : "Not connected"}</span>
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
          );
        })}
      </ul>
      {people.length === 0 && <p className="share-empty">No one else has access yet.</p>}
    </section>
  );
}

/**
 * One first-time device asking to join: who it is, the code to compare (Secured), a role, Admit and
 * Decline. A Secured request takes its code for display as soon as it is shown, so the code sits in
 * the request itself; Admit stays unavailable until the code is on screen (SPEC-009 REQ-084.3). The
 * Share dialog and the people popover both show requests with this row.
 */
export function RequestRow({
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
  const [role, setRole] = useState<MemberRole>(defaultAdmitRole);
  // The code the core returned to this view; the status carries it too once it is read again.
  const [shownCode, setShownCode] = useState<string | null>(null);
  const [reading, setReading] = useState(false);
  const asked = useRef(false);
  const now = useSecondClock();
  const { code, admissible } = requestAdmission(request, shownCode);
  // The core refuses Admit, Decline and Show code once the request expired.
  const { expired } = request;
  const takeCode = () => {
    setReading(true);
    void onShowCode(request)
      .then(setShownCode)
      .finally(() => {
        setReading(false);
      });
  };
  useEffect(() => {
    if (!request.needs_code || expired || code !== null || asked.current) return;
    asked.current = true;
    takeCode();
  });
  return (
    <li className="share-request" data-expired={expired || undefined}>
      <div className="share-request-head">
        <Avatar
          entry={{
            key: request.pin,
            pin: request.pin,
            name: request.label,
            isSelf: false,
            connected: false,
            openFile: null,
          }}
        />
        <span className="share-person-name">
          {request.label}
          <span className="share-person-detail" title={`Key ${request.fingerprint}`}>
            {requestDetail(request)} · {requestAge(request, now.getTime())}
          </span>
        </span>
      </div>
      {request.name_conflict !== null && (
        <InlineNotice severity="warning">{nameConflictText(request.name_conflict)}</InlineNotice>
      )}
      {request.needs_code && (
        <div className="share-code">
          {code === null ? (
            <Button size="small" disabled={busy || reading || expired} onClick={takeCode}>
              Show code
            </Button>
          ) : (
            <>
              <span className="share-code-question">Check {request.label} sees</span>
              <span className="share-code-digits" aria-label={`Code ${code}`}>
                {code}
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
          disabled={busy || expired}
          onChange={setRole}
        />
        <Button
          variant="prominent"
          size="small"
          disabled={busy || expired || !admissible}
          title={expired || admissible ? undefined : "Compare the code first"}
          onClick={() => {
            onAdmit(request, role);
          }}
        >
          Admit
        </Button>
        <Button
          size="small"
          disabled={busy || expired}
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
