# T0 — Claude Code fork probe (2026-11-01)

Claude Code 2.1.296 on Windows 11. The model was `haiku`, to keep the cost low. There were three non-interactive calls
(`-p`, `--output-format json`).

1. In folder `a`, a session was started that holds the code word `PINEAPPLE-42`. Session
   `10000000-0000-4000-8000-000000000001`, stored under the project folder for `a`, 29 lines.
2. In folder `b`, the session was forked with
   `--resume 10000000-0000-4000-8000-000000000001 --fork-session --session-id 10000000-0000-4000-8000-000000000002`.
   - Exit 0, `is_error: false`.
   - The answer was `PINEAPPLE-42`, so the fork holds the parent's history.
   - The reported `session_id` was the requested `10000000-0000-4000-8000-000000000002`.
   - The fork is stored under the project folder for `b`.
   - The original session file still has 29 lines, so it is unchanged.
3. In folder `b`, the fork was resumed with `--resume 10000000-0000-4000-8000-000000000002`. The answer was `PINEAPPLE-42` and `FORK-RESUMED`,
   with the same session id.

Result: **pass**.
- A fork from another working directory finds the parent session.
- `--session-id` is accepted together with `--fork-session`.
- Later turns can resume the fork from the side chat's own folder.

Per D18, Claude Code reports `fork_session` as `Available`.

Note: without stdin redirected, Claude Code waits 3 s for stdin. A fork invocation must supply or close stdin, like
any other turn.
