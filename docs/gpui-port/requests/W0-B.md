# W0-B requests

No kit or vendor change is needed for the runtime core. Two findings for the
owner of `tools/ui` (W0-A, then the kit steward):

## `pid_is` fails under `pipefail`

`tools/ui/lib.sh`:

```sh
tr '\0' ' ' <"/proc/$pid/cmdline" | grep -q -- "$what"
```

`grep -q` exits at the first match; `tr` can then die of SIGPIPE, and with
`set -o pipefail` the pipeline fails. `mochi.sh` then prints `mochid exited`
for a mochid that runs (seen once in session `w0b`). Suggested fix: read the
command line into a variable first, then match it:

```sh
local cmdline
cmdline=$(tr '\0' ' ' <"/proc/$pid/cmdline") || return 1
[[ $cmdline == *"$what"* ]]
```

## Session mochid reaches the system bus

The dead `DBUS_SESSION_BUS_ADDRESS` keeps the session bus out, but the
network module still talks to NetworkManager on the system bus. In session
`w0b` mochid logged `not NetworkManager's secret agent ... An agent with this
ID is already registered for this user`: the user's own mochid held it. If
the user's mochid restarts while a test session runs, the test mochid could
take the agent. A `--modules` list without `network` for sessions that don't
need it, or a config with `network` disabled, would avoid it.
