import { type ReactElement, useContext, useEffect, useRef, useState } from "react";
import { Button, Icon, InfoButton, InlineNotice } from "../../components";
import type { PhoneAccessStatus } from "../../generated/bindings";
import { writeClipboardText } from "../../ipc/clipboard";
import { describeFailure, hasHost } from "../../ipc/host";
import {
  invitePhone,
  openPhonePairing,
  phoneStatus,
  revokePhone,
  startPhoneAccess,
  stopPhoneAccess,
} from "../../ipc/phone";
import { detectPlatform } from "../../theme/platform";
import { phoneFingerprint } from "./PhonePairingApproval";
import { PhonePairingQr } from "./PhonePairingQr";
import { Searchable } from "./Searchable";
import { SettingsPage } from "./SettingsPage";
import { SettingsRow } from "./SettingsRow";
import { SettingsSection } from "./SettingsSection";
import { matchesQuery, SettingsSearchContext } from "./settingsSearch";
import "./phoneSettings.css";

const manualTerms = ["Use a pairing link", "Create pairing link", "Phone’s Wi-Fi address"];
const accessTerms = [
  "Phone access",
  "Turn on and pair",
  "Home Wi-Fi access",
  "Pair a phone",
  "Pair Android phone",
  "Scan QR code",
  ...manualTerms,
];
const networkTerms = ["Network", "Computer’s Wi-Fi address", "Choose a network address", "IP address"];
const deviceTerms = ["Paired phones", "Remove access", "Fingerprint"];
export const phoneSearchTerms = [...accessTerms, ...networkTerms, ...deviceTerms];

/** Text drafts belong to the Settings session so switching tabs does not discard a chosen adapter. */
export interface PhoneAddressDraft {
  computer: string;
  phone: string;
}

interface PhoneSettingsProps {
  addresses: PhoneAddressDraft;
  changeAddresses: (addresses: PhoneAddressDraft) => void;
  onPairing?: (() => void) | undefined;
}

export function PhoneSettings({ addresses, changeAddresses, onPairing }: PhoneSettingsProps): ReactElement {
  const [status, setStatus] = useState<PhoneAccessStatus | null>(null);
  const [manualOpen, setManualOpen] = useState(false);
  const [qrExpanded, setQrExpanded] = useState(false);
  const manualInput = useRef<HTMLInputElement>(null);
  const createLinkButton = useRef<HTMLButtonElement>(null);
  const manualButton = useRef<HTMLButtonElement>(null);
  const { query, titleMatches } = useContext(SettingsSearchContext);
  const [link, setLink] = useState<string | null>(null);
  const [readError, setReadError] = useState<string | null>(null);
  const [actionError, setActionError] = useState<string | null>(null);
  const [copied, setCopied] = useState(false);
  const [busy, setBusy] = useState(false);
  const writing = useRef(false);
  const pairingOpen = status?.pairing_open === true;
  useEffect(() => {
    if (pairingOpen) onPairing?.();
  }, [pairingOpen, onPairing]);

  useEffect(() => {
    if (!hasHost() || busy) return;
    let active = true;
    let timer: ReturnType<typeof setTimeout>;
    async function refresh() {
      try {
        const next = await phoneStatus();
        if (!active) return;
        setStatus(next);
        setReadError(null);
        if (!next.pairing_open || next.pending.length) setLink(null);
      } catch (cause) {
        if (!active) return;
        setStatus(null);
        setReadError(describeFailure(cause));
      }
      timer = setTimeout(() => void refresh(), 2000);
    }
    void refresh();
    return () => {
      active = false;
      clearTimeout(timer);
    };
  }, [busy]);

  async function run(action: () => Promise<void>) {
    if (writing.current) return;
    writing.current = true;
    setBusy(true);
    setActionError(null);
    try {
      await action();
      setStatus(await phoneStatus());
    } catch (cause) {
      setActionError(describeFailure(cause));
    } finally {
      writing.current = false;
      setBusy(false);
    }
  }

  const running = status?.state === "Running";
  const windows = detectPlatform(navigator.userAgent) === "windows";
  const waiting = !running && status?.remembered_network === true;
  const firstPairing = status?.paired.length === 0;
  async function pair(manual: boolean) {
    if (!running)
      await startPhoneAccess(addresses.computer.trim() || null, manual ? addresses.phone.trim() : null);
    try {
      if (manual) {
        setLink(await invitePhone());
        setCopied(false);
      } else {
        await openPhonePairing();
        setQrExpanded(false);
        setLink(null);
      }
      setManualOpen(false);
      onPairing?.();
    } catch (cause) {
      if (!running) await stopPhoneAccess();
      throw cause;
    }
  }

  const nearbyPairing = running && pairingOpen && status.phone_address === null && status.pending.length === 0;
  const showQr = nearbyPairing && (status.advertising !== true || qrExpanded);
  const canUseLink = status !== null && !status.remembered_network && (!running || status.phone_address !== null) && !link && !pairingOpen;
  const searchingForLink =
    !titleMatches && query !== "" && manualTerms.some((term) => matchesQuery(query, term));
  const showLinkForm = canUseLink && (manualOpen || searchingForLink);
  let heading = "Remote control is off";
  let instruction = "";
  if (!status) {
    heading = readError ? "Phone access unavailable" : "Checking phone access…";
  } else if (waiting) {
    heading = "Waiting for your private network";
  } else if (!running) {
    instruction = firstPairing
      ? "Turn on remote control to pair your first phone over home Wi-Fi."
      : "Start access for a paired phone, or pair another phone.";
  } else {
    heading = "Remote control is on";
    instruction = "On your phone, open Connections and select this computer.";
    if (status.pending.length) {
      heading = "Waiting for your approval";
      instruction = "";
    } else if (nearbyPairing) {
      heading = "Connect your phone";
      instruction = showQr
        ? (status.advertising === false ? "Nearby search is unavailable. " : "") +
          "On your phone, choose Add connection → Scan QR code."
        : "Choose this computer under Nearby devices on your phone. If you have a saved computer, open Connections → Add connection first.";
    } else if (pairingOpen) {
      heading = "Pairing link ready";
      instruction = link
        ? "Paste the link into PeerSpec on your phone, then compare the fingerprints."
        : "Use the link you copied, or stop phone access to create another.";
    }
  }

  async function stop() {
    await stopPhoneAccess();
    setLink(null);
    setManualOpen(false);
  }

  return (
    <SettingsPage title="Remote control">
      <Searchable terms={accessTerms}>
        <section className="phone-access" data-layout={showQr ? "qr" : undefined} aria-label="Phone access">
          {showQr && status.address && status.port && status.host_pin ? (
            <PhonePairingQr address={status.address} port={status.port} hostPin={status.host_pin} />
          ) : (
            <span className="phone-access-icon" data-running={running || undefined}>
              <Icon name="phone" size={24} />
            </span>
          )}
          <div className="phone-access-body">
            <div className="phone-access-heading">
              <h3>{showLinkForm ? "Pair with a link" : heading}</h3>
              {!showQr && !showLinkForm && (
                <InfoButton
                  title="About phone access"
                  details={
                    windows
                      ? "Starting Remote control for a paired phone remembers this Private network. PeerSpec reconnects here when it opens. Stop remote control turns this off."
                      : "Pairing requires your approval on this computer. Access stops when you quit PeerSpec or after 15 minutes without activity from an approved phone."
                  }
                />
              )}
            </div>
            {!showLinkForm && instruction && <p>{instruction}</p>}
            {link && status?.host_pin && (
              <div className="phone-fingerprint">
                Computer fingerprint <code>{phoneFingerprint(status.host_pin)}</code>
              </div>
            )}
            {!status && readError && (
              <Button disabled={busy} onClick={() => void run(stop)}>Stop remote control</Button>
            )}
            {status && !showLinkForm && (
              <div className="phone-access-actions">
                {running || waiting ? (
                  <>
                    {nearbyPairing && status.advertising === true && (
                      <Button aria-expanded={qrExpanded} onClick={() => setQrExpanded(!qrExpanded)}>
                        {qrExpanded ? "Hide QR code" : "Show QR code"}
                      </Button>
                    )}
                    {running && !pairingOpen && status.phone_address === null && (
                      <Button variant="prominent" disabled={busy} onClick={() => void run(() => pair(false))}>
                        Pair a phone
                      </Button>
                    )}
                    {windows && running && !firstPairing && !pairingOpen && !status.remembered_network && (
                      <Button disabled={busy} onClick={() => void run(() => startPhoneAccess(status.address, null, true))}>
                        Keep on for this network
                      </Button>
                    )}
                    {link && (
                      <Button
                        variant="prominent"
                        disabled={busy}
                        onClick={() =>
                          void run(async () => {
                            await writeClipboardText(link);
                            setCopied(true);
                          })
                        }
                      >
                        {copied ? "Copied" : "Copy link"}
                      </Button>
                    )}
                    <Button disabled={busy} onClick={() => void run(stop)}>
                      Stop remote control
                    </Button>
                  </>
                ) : (
                  <>
                    <Button
                      variant="prominent"
                      disabled={busy}
                      onClick={() => void run(() => firstPairing
                        ? pair(false)
                        : startPhoneAccess(addresses.computer.trim() || null, null, windows))}
                    >
                      {firstPairing ? "Turn on and pair" : "Start remote control"}
                    </Button>
                    {!firstPairing && (
                      <Button disabled={busy} onClick={() => void run(() => pair(false))}>Pair a phone</Button>
                    )}
                  </>
                )}
                {canUseLink && (
                  <Button
                    ref={manualButton}
                    variant="borderless"
                    disabled={busy}
                    onClick={() => {
                      setManualOpen(true);
                      requestAnimationFrame(() => (manualInput.current ?? createLinkButton.current)?.focus());
                    }}
                  >
                    Use a pairing link
                  </Button>
                )}
              </div>
            )}
            {showLinkForm && (
              <form
                className="phone-link-form"
                onSubmit={(event) => {
                  event.preventDefault();
                  if (!busy && (running || addresses.phone.trim())) void run(() => pair(true));
                }}
              >
                {running ? (
                  <span>
                    Phone’s Wi-Fi address <code>{status.phone_address}</code>
                  </span>
                ) : (
                  <label>
                    Phone’s Wi-Fi address
                    <input
                      ref={manualInput}
                      className="settings-text-input"
                      value={addresses.phone}
                      spellCheck={false}
                      placeholder="192.168.1.42"
                      autoComplete="off"
                      required
                      onChange={(event) => changeAddresses({ ...addresses, phone: event.target.value })}
                    />
                  </label>
                )}
                {!running && <p>Shown on your phone’s pairing-link screen.</p>}
                <div className="phone-access-actions">
                  <Button
                    ref={createLinkButton}
                    submit
                    variant="prominent"
                    disabled={busy || (!running && !addresses.phone.trim())}
                  >
                    Create pairing link
                  </Button>
                  {!searchingForLink && (
                    <Button
                      variant="borderless"
                      onClick={() => {
                        setManualOpen(false);
                        requestAnimationFrame(() => manualButton.current?.focus());
                      }}
                    >
                      Cancel
                    </Button>
                  )}
                  {running && (
                    <Button disabled={busy} onClick={() => void run(stop)}>
                      Stop remote control
                    </Button>
                  )}
                </div>
              </form>
            )}
          </div>
        </section>
      </Searchable>
      {(actionError || readError) && <InlineNotice>{actionError ?? readError}</InlineNotice>}
      {status && (
        <Searchable terms={networkTerms}>
          <SettingsSection title="Network">
            <SettingsRow label="Computer’s Wi-Fi address" searchTerms={networkTerms}>
              {running ? (
                <code className="phone-endpoint">{status.address}</code>
              ) : (
                <input
                  className="settings-text-input phone-endpoint"
                  aria-label="Computer’s Wi-Fi address"
                  placeholder="Automatic"
                  spellCheck={false}
                  autoComplete="off"
                  value={addresses.computer}
                  onChange={(event) => changeAddresses({ ...addresses, computer: event.target.value })}
                />
              )}
            </SettingsRow>
          </SettingsSection>
        </Searchable>
      )}
      {!!status?.paired.length && (
        <Searchable terms={deviceTerms}>
          <SettingsSection title="Paired phones">
            {status.paired.map((device) => (
              <SettingsRow
                key={device.pin}
                label={device.name}
                searchTerms={deviceTerms}
                description={<code>{phoneFingerprint(device.pin)}</code>}
              >
                <Button disabled={busy} onClick={() => void run(() => revokePhone(device.pin))}>
                  Remove access
                </Button>
              </SettingsRow>
            ))}
          </SettingsSection>
        </Searchable>
      )}
    </SettingsPage>
  );
}
