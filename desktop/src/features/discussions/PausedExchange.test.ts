// @vitest-environment happy-dom
import { act, createElement as h } from "react";
import { expect, it, vi } from "vitest";

import { click, mount, query } from "../../components/mountForTest";
import { PausedExchange } from "./PausedExchange";

it("lets the agents continue once per click", async () => {
  let finish = () => {};
  const onContinue = vi.fn(
    () =>
      new Promise<void>((resolve) => {
        finish = resolve;
      }),
  );
  const view = mount(h(PausedExchange, { onContinue }));
  const button = query(view.container, "button") as HTMLButtonElement;
  expect(button.textContent).toBe("Let them continue");
  click(button);
  click(button);
  expect(onContinue).toHaveBeenCalledOnce();
  expect(button.disabled).toBe(true);
  await act(async () => {
    finish();
    await Promise.resolve();
  });
  expect(button.disabled).toBe(false);
  view.unmount();
});
