// @vitest-environment happy-dom
import { createElement as h } from "react";
import { expect, it, vi } from "vitest";

import { click, mount, query } from "../../components/mountForTest";
import { PointerModeControl } from "./PointerModeControl";
import { ReaderControlsProvider, type ReaderDocument, useReaderControls } from "./ReaderControls";

vi.mock("../discussions/DiscussionsContext", () => ({ useDiscussionScope: () => ({ canComment: true }) }));

it("enables agent pointing for extension diagrams and leaves it when entering Source or another document", () => {
  const diagram: ReaderDocument = {
    key: { specificationId: "s1", path: "model.demo.yaml" },
    kind: "SourceText",
    viewer: {
      plugin_id: "event-demo",
      plugin_name: "Event demo",
      entry: "viewer.html",
      requests: true,
      edits: false,
      request_snapshots: false,
      reveal_artifacts: false,
    },
  };
  function SourceButton() {
    const { mode, setMode } = useReaderControls();
    return h(
      "button",
      {
        className: "switch-presentation",
        onClick: () => {
          setMode(mode === "read" ? "source" : "read");
        },
      },
      "Switch presentation",
    );
  }
  const render = (document: ReaderDocument) =>
    h(ReaderControlsProvider, { document, children: h("div", null, h(PointerModeControl), h(SourceButton)) });
  const view = mount(render(diagram));
  const agent = () => query(view.container, 'button[aria-label="Your agent"]') as HTMLButtonElement;
  expect(agent().disabled).toBe(false);
  expect((query(view.container, 'button[aria-label="Chat"]') as HTMLButtonElement).disabled).toBe(true);
  click(agent());
  expect(agent().getAttribute("aria-pressed")).toBe("true");
  click(query(view.container, 'button[aria-label="Leave pointer mode"]'));
  expect(agent().getAttribute("aria-pressed")).toBe("false");
  click(agent());
  click(query(view.container, ".switch-presentation"));
  expect(agent().disabled).toBe(true);
  click(query(view.container, ".switch-presentation"));
  expect(agent().disabled).toBe(false);
  expect(agent().getAttribute("aria-pressed")).toBe("false");
  click(agent());
  view.rerender(render({ ...diagram, key: { ...diagram.key, path: "other.demo.yaml" } }));
  expect(agent().getAttribute("aria-pressed")).toBe("false");
  view.rerender(render({ ...diagram, kind: "Markdown", viewer: null }));
  expect((query(view.container, 'button[aria-label="Chat"]') as HTMLButtonElement).disabled).toBe(false);
  view.unmount();
});
