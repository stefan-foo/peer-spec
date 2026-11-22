import { traceReplacement } from "./retry-work-trace.scenario.mjs";

export const name = "queued-retry-trace";
export const description = "Retry in the failed transcript restarts the ordered request and shows its live work";
export const run = (app) => traceReplacement(app, "queued-retry");
