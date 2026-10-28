// @vitest-environment happy-dom
import { createElement as h } from "react";
import { expect, it, vi } from "vitest";

import { mount, pressKey, query } from "../../components/mountForTest";
import type { Attachment } from "../../generated/bindings";
import { AttachmentPreview } from "./AttachmentPreview";

vi.mock("../../ipc/attachments", () => ({
  attachmentUrl: (digest: string) => `/attachment/${digest}`,
  openAttachment: vi.fn(),
}));
vi.mock("./copyAttachmentImage", () => ({ copyAttachmentImage: vi.fn() }));

const image = (name: string): Attachment => ({
  id: name,
  name,
  media_type: "image/png",
  bytes: 100,
  width: 10,
  height: 10,
  digest: name.repeat(64).slice(0, 64),
});

it("preserves image navigation while Escape uses the shared modal cancellation handler", () => {
  const onClose = vi.fn();
  const view = mount(
    h(AttachmentPreview, { images: [image("first"), image("second")], initialIndex: 0, onClose }),
  );
  try {
    const dialog = query(view.container, "dialog");
    pressKey(dialog, "ArrowRight");
    expect(dialog.getAttribute("aria-label")).toBe("Preview of second");
    pressKey(dialog, "ArrowLeft");
    expect(dialog.getAttribute("aria-label")).toBe("Preview of first");
    expect(onClose).not.toHaveBeenCalled();
    expect(pressKey(dialog, "Escape").defaultPrevented).toBe(true);
    expect(onClose).toHaveBeenCalledOnce();
  } finally {
    view.unmount();
  }
});
