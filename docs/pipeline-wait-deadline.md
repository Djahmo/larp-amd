# Shared deadline for budgeted graphics waits

`LARP_PIPELINE_WAIT_DEADLINE=1` is an experimental alternative for the
graphics worker waits selected by `LARP_PIPELINE_WAIT_MS`. It is off by
default. The idea comes from the local Darner shared-deadline work; this
implementation is adapted to Larp's budgeted worker path.

The existing policy reserves all the frame's remaining allowance for one
recording thread, then refunds the unused part when it returns. A second
thread can therefore receive no allowance while the first is still waiting.
That policy limits the sum of overlapping waits. The optional policy instead
lets those threads wait concurrently until one common window expires.

The first nonzero request starts the window. Later requests in that frame
receive only its remaining time, and cannot restart an expired window. An
older frame cannot replace a newer frame's deadline. The granted window
includes its original start time, so preemption before entering the wait,
lock acquisition and condition-variable wakeups do not renew it. The mutex
protecting the deadline is released before waiting.

This changes the meaning of the budget. The sum of concurrent thread waits
can exceed the window's elapsed duration, and OS scheduling can delay a
thread's return beyond it. Diagnostics continue to add each thread's actual
wait time. This is not a hard limit on the whole frame or on driver PSO
creation. Full waits, compute/lasting pipelines, synchronous builds and
the preload queues retain their existing rules.

## Trying it

Use the same `LARP_PIPELINE_WAIT_MS`, executable, scene, settings and cache
state with the switch `0` and `1`. For example, in a direct-launch shell:

```powershell
$env:LARP_PIPELINE_WAIT_MS = '8'
$env:LARP_PIPELINE_WAIT_DEADLINE = '1'
.\bin\larp.exe run 'C:\path\to\title.exe' --execute
```

The packaged `bin/launch.ps1` clears inherited `LARP_*` variables; the
switch must be set by your own launcher or passed to the executable directly
through its environment. This is currently a diagnostic option, not an F10
setting. The existing budget log includes `shared_deadline` when a nonzero
wait budget is selected. Set the switch to `0` or unset it for the original
reservation policy.

## Validation and limits

The pure deadline tests cover simultaneous recorders, shared remaining time,
expiry, stale frames, time between grant and wait, a zero budget and attempts
to extend an existing window. Their clock is supplied by the test: no GPU,
game files or sleeps are required.

These tests establish the wait policy, not an FPS improvement. Runtime
comparisons still need to measure actual dropped calls, frame times and
rendering correctness. Report shader, PSO and driver cache states separately;
a previously learned pipeline list is also prior scene knowledge. A longer
preload is not faster compilation, and a warm run cannot establish first-use
performance with empty caches. No performance gain or fix for missing models
is claimed for this experimental switch yet.
