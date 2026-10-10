import { describe, expect, it } from "vitest";

import type { SubmitReceipt, SubmitRequest } from "../../generated/bindings";
import { CommandError } from "../../ipc/host";
import { mayHaveTakenEffect, submitOnce } from "./submitFlow";

const request: SubmitRequest = {
  draft_id: "d1",
  draft_revision: 4,
  submission_id: "s1",
  content_digest: "c",
  mode: "Post",
  target_run: null,
  choice: null,
  refinement_id: null,
};

const receipt: SubmitReceipt = {
  submission_id: "s1",
  draft_id: "d1",
  draft_revision: 4,
  conversation_id: "c1",
  message_id: "m1",
  action: "None",
};

function failure(code: string): CommandError {
  return new CommandError({
    kind: "workbench",
    failure: { code, message: `core said ${code}`, store_refusal: null },
  });
}

/** Fakes the two commands and counts the calls, so a test can tell a blind resubmission. */
function fakeApi(submit: () => Promise<SubmitReceipt>, lookup: () => Promise<SubmitReceipt | null>) {
  const calls = { submit: 0, receipt: 0 };
  return {
    calls,
    api: {
      submitAndAct: () => {
        calls.submit += 1;
        return submit();
      },
      submissionReceipt: () => {
        calls.receipt += 1;
        return lookup();
      },
    },
  };
}

describe("submitOnce", () => {
  it("asks for the receipt after an unknown outcome and adopts what the core recorded", async () => {
    const { api, calls } = fakeApi(
      () => Promise.reject(failure("outcome_unknown")),
      () => Promise.resolve(receipt),
    );
    expect(await submitOnce(api, request)).toEqual({ kind: "committed", receipt });
    expect(calls).toEqual({ submit: 1, receipt: 1 });
  });

  it("never sends again when the receipt is absent or cannot be read", async () => {
    const absent = fakeApi(
      () => Promise.reject(failure("outcome_unknown")),
      () => Promise.resolve(null),
    );
    expect((await submitOnce(absent.api, request)).kind).toBe("unconfirmed");
    expect(absent.calls).toEqual({ submit: 1, receipt: 1 });

    const unreadable = fakeApi(
      () => Promise.reject(failure("storage")),
      () => Promise.reject(failure("io")),
    );
    expect((await submitOnce(unreadable.api, request)).kind).toBe("unconfirmed");
    expect(unreadable.calls).toEqual({ submit: 1, receipt: 1 });
  });

  it("does not take another draft revision's receipt for its own", async () => {
    const { api } = fakeApi(
      () => Promise.reject(failure("outcome_unknown")),
      () => Promise.resolve({ ...receipt, draft_revision: 3 }),
    );
    expect((await submitOnce(api, request)).kind).toBe("unconfirmed");
  });

  it("settles a typed refusal without asking for a receipt", async () => {
    const { api, calls } = fakeApi(
      () => Promise.reject(failure("conflict")),
      () => Promise.resolve(null),
    );
    expect(await submitOnce(api, request)).toMatchObject({ kind: "refused", code: "conflict" });
    expect(calls.receipt).toBe(0);
  });
});

describe("mayHaveTakenEffect", () => {
  it("treats codes the build does not know, and failures without a code, as uncertain", () => {
    expect(mayHaveTakenEffect("outcome_unknown")).toBe(true);
    expect(mayHaveTakenEffect("a_newer_code")).toBe(true);
    expect(mayHaveTakenEffect(undefined)).toBe(true);
    expect(mayHaveTakenEffect("mode_change_pending")).toBe(false);
    expect(mayHaveTakenEffect("steering_target_ended")).toBe(false);
  });
});
