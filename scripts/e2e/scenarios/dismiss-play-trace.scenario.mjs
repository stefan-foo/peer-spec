import { traceReplacement } from "./retry-work-trace.scenario.mjs";

export const name = "dismiss-play-trace";
export const description = "Dismiss a personal edit's setup failure, then Play shows live work before the replacement answers";
export const run = (app) => traceReplacement(app, "dismiss-play");
