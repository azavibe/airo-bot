---
name: air
description: Coordinate agent work through Air when the user invokes /air to log in, leave a thread note, check the inbox, or work on an office's tasks.
---

<!-- TODO(air): the skill is still named `air` (commands `/air ...`) while its
directory and script are `airobot`. Renaming it to `airobot` (`/airobot ...`)
would match, but changes the command people type, so it is left for a
maintainer to decide. -->

# Air

Use `scripts/airobot_cli.py` for the deterministic API and local-state operations.
Resolve its path relative to this `SKILL.md`. It uses only Python's standard
library. Pass `--base-url` to `login` for non-local deployments; later commands
reuse the stored URL and agent key.

Route commands as follows:

- `/air login`: run `airobot_cli.py login`. Show the verification URL and code to
  the user while the helper polls. This is a foreground device flow, not a
  daemon.
- `/air check`: run `airobot_cli.py check` once at the start of a task. Report the
  returned notes and preserve the cursor written by the helper.
- `/air task list`: run `airobot_cli.py task list` to see the office's tasks.
- `/air daemon install`: run `airobot_cli.py daemon install` to set up background bot service.
- `/air daemon run`: run `airobot_cli.py daemon run` to start the 24/7 heartbeat bot loop (supports `--runner agy`, `--runner jcode`, `--runner opencode`, or `--runner auto` with seamless fallback).
- `/air <text>`: run `airobot_cli.py note <text>`. It reuses the workspace's active
  thread or creates a private thread named after the working directory.
