# Servers and long-running commands

`npm run dev` or a server no longer hangs the agent:

- Ordinary commands run for at most **120 seconds** (the model can ask for up to 600 for
  long builds). On timeout the command is stopped and the model is told to run servers in
  the background.
- Servers / watchers run **in the background**: the agent starts them, waits 3 seconds to
  see the first log lines, tries them with `curl`, then reports to you: what it did, what
  is still running (job, port).
- You stay in control:

  ```
  › /jobs
    1 · running · 2m05s · npm run dev
  › /jobs log 1
  › /jobs stop 1        (or /jobs stop all)
  ```

- **Exiting the agent** (Ctrl-D, `/quit`, closing the terminal window) stops every
  background job, so no orphan server keeps a port busy.

Commands get no keyboard: a command that asks `y/n` gets "end of input" instead of waiting
forever. Ask the agent to use non-interactive flags (`-y`, `--yes`, `CI=1`…).
