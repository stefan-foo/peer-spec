import { useEffect, useMemo, useState } from "react";

import type {
  EncodedPeerToken,
  Message,
  PeerTokenKind,
  PersonRef,
  ReplicaStatus,
} from "../../generated/bindings";
import { encodePeerToken } from "../../ipc/composer";
import { describeFailure } from "../../ipc/host";
import type { AddressablePerson } from "./completion";

/**
 * The people a shared discussion's `@` list offers (REQ-114.3): everyone who wrote in it, then the
 * other members a joined specification reports, each once and never yourself. A host's share
 * reports its members by key pin only (`SharePerson` has no person identity), so on the host the
 * list holds the people who already wrote.
 */
export function addressablePeople(
  messages: ReadonlyArray<Pick<Message, "person">>,
  replica: Pick<ReplicaStatus, "people"> | null,
): PersonRef[] {
  const seen = new Set<string>();
  const people: PersonRef[] = [];
  for (const person of [
    ...messages.map((message) => message.person),
    ...(replica?.people ?? []).map((entry) => entry.person),
  ]) {
    if (person.is_self || seen.has(person.id)) continue;
    seen.add(person.id);
    people.push(person);
  }
  return people;
}

/**
 * The people the `@` list offers with their tokens, which the core encodes with each person's key
 * pin (`encode_peer_token`); `kind` `"agent"` encodes the token of their agent instead (REQ-115.2).
 * A person shows once their token is known; a person whose token could not be encoded is left out
 * and `failure` says why.
 */
export function useAddressablePeople(
  people: ReadonlyArray<PersonRef>,
  kind: PeerTokenKind = "person",
): {
  people: ReadonlyArray<AddressablePerson>;
  failure: string | null;
} {
  const [tokens, setTokens] = useState<ReadonlyMap<string, EncodedPeerToken>>(new Map());
  const [failure, setFailure] = useState<string | null>(null);
  useEffect(() => {
    let current = true;
    const missing = people.filter((person) => !tokens.has(person.id));
    if (missing.length === 0) return undefined;
    Promise.all(
      missing.map((person) => encodePeerToken(kind, person.id).then((token) => [person.id, token] as const)),
    ).then(
      (encoded) => {
        if (!current) return;
        setTokens((known) => new Map([...known, ...encoded]));
      },
      (error: unknown) => {
        if (current) {
          setFailure(`${kind === "agent" ? "Agents" : "People"} can’t be tagged: ${describeFailure(error)}`);
        }
      },
    );
    return () => {
      current = false;
    };
  }, [people, tokens, kind]);
  const addressable = useMemo(
    () =>
      people.flatMap((person) => {
        const token = tokens.get(person.id);
        return token === undefined ? [] : [{ person, token }];
      }),
    [people, tokens],
  );
  return { people: addressable, failure };
}
