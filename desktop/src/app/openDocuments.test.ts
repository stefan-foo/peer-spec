// @vitest-environment happy-dom
import { createElement as h, StrictMode, act } from "react";
import { describe, expect, it, vi } from "vitest";

import { mount } from "../components/mountForTest";
import type { OpenDocument } from "../generated/bindings";
import { OpenDocumentRegistrations } from "./openDocumentRegistrations";
import { OpenDocumentsProvider, useOpenDocument } from "./OpenDocuments";

const send = vi.hoisted(() => vi.fn<(_documents: OpenDocument[]) => Promise<void>>(() => Promise.resolve()));
vi.mock("../ipc/documents", () => ({ setOpenDocuments: send }));
const document: OpenDocument = { specification_id: "s1", relative_path: "tasks.md", revision: "r1" };

function Shown({ value }: { value: OpenDocument | null }) {
  useOpenDocument(value);
  return null;
}

describe("displayed documents", () => {
  it("registers across StrictMode replay, revision changes and navigation, then releases on unmount", async () => {
    send.mockClear();
    const tree = (value: OpenDocument | null) =>
      h(StrictMode, null, h(OpenDocumentsProvider, null, h(Shown, { value })));
    const view = mount(tree(document));
    await act(async () => {
      await Promise.resolve();
    });
    expect(send).toHaveBeenLastCalledWith([document]);
    view.rerender(tree({ ...document, revision: "r2" }));
    await act(async () => {
      await Promise.resolve();
    });
    expect(send).toHaveBeenLastCalledWith([{ ...document, revision: "r2" }]);
    view.rerender(tree(null));
    await act(async () => {
      await Promise.resolve();
    });
    expect(send).toHaveBeenLastCalledWith([]);
    view.rerender(tree(document));
    await act(async () => {
      await Promise.resolve();
    });
    view.unmount();
    await act(async () => {
      await Promise.resolve();
    });
    expect(send).toHaveBeenLastCalledWith([]);
  });

  it("serializes writes and coalesces newer revisions while a registration is in flight", async () => {
    let finish: (() => void) | undefined;
    const write = vi
      .fn<(_documents: OpenDocument[]) => Promise<void>>()
      .mockImplementationOnce(
        () =>
          new Promise<void>((resolve) => {
            finish = resolve;
          }),
      )
      .mockResolvedValue(undefined);
    const registrations = new OpenDocumentRegistrations(write, vi.fn());
    registrations.replace("reader", document);
    registrations.replace("reader", { ...document, revision: "r2" });
    registrations.replace("reader", { ...document, revision: "r3" });
    expect(write).toHaveBeenCalledOnce();
    finish?.();
    await vi.waitFor(() => {
      expect(write).toHaveBeenCalledTimes(2);
    });
    expect(write).toHaveBeenLastCalledWith([{ ...document, revision: "r3" }]);
  });

  it("keeps a shown discussion's file when the reader navigates away and reports failures", async () => {
    const write = vi.fn<(_documents: OpenDocument[]) => Promise<void>>().mockResolvedValue(undefined);
    const settled = vi.fn();
    const registrations = new OpenDocumentRegistrations(write, settled);
    registrations.replace("reader", document);
    registrations.replace("discussion", document);
    await vi.waitFor(() => {
      expect(write).toHaveBeenCalledTimes(2);
    });
    expect(write).toHaveBeenLastCalledWith([document]);
    registrations.replace("reader", null);
    await vi.waitFor(() => {
      expect(write).toHaveBeenCalledTimes(3);
    });
    expect(write).toHaveBeenLastCalledWith([document]);
    write.mockRejectedValueOnce(new Error("watch limit"));
    registrations.clear();
    await vi.waitFor(() => {
      expect(settled).toHaveBeenLastCalledWith(expect.any(Error));
    });
  });
});
