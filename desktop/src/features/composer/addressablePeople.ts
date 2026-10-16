import { useEffect, useMemo, useState } from "react";

import type { EncodedPeerToken, PersonRef } from "../../generated/bindings";
import { encodePeerToken } from "../../ipc/composer";
import { describeFailure } from "../../ipc/host";
import type { AddressablePerson } from "./completion";

/**
 * The people the `@` list offers (those whose agents the core offers, REQ-114.3) with their tokens, which the core encodes with each person's key
 * pin (`encode_peer_token`). A person shows once their token is known; a person whose token could
 * not be encoded is left out and `failure` says why.
 */
export function useAddressablePeople(people: ReadonlyArray<PersonRef>): {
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
      missing.map((person) => encodePeerToken(person.id).then((token) => [person.id, token] as const)),
    ).then(
      (encoded) => {
        if (!current) return;
        setTokens((known) => new Map([...known, ...encoded]));
      },
      (error: unknown) => {
        if (current) {
          setFailure(`People can’t be mentioned: ${describeFailure(error)}`);
        }
      },
    );
    return () => {
      current = false;
    };
  }, [people, tokens]);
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
