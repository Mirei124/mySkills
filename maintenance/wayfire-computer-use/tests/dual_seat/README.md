# Second seat experiment

From the repository root run

```sh
./.venv/bin/python maintenance/wayfire-computer-use/tests/dual_seat/run.py
```

Requires Wayfire and its development headers, wlroots, g++, pkg-config, xkbcommon, GTK 3, Qt 6 Widgets with Wayland support, wayland-info and Chromium. The script prints a private temporary directory containing compiled fixtures, client protocol logs, seat listings and compositor logs. It needs permission to bind local Wayland sockets. Only load the plugin through this test. It changes the default seat in a disposable headless compositor.

The plugin publishes a second wlroots seat when loaded, before clients connect. It supplies both seats with synthetic keyboards and directs pointer and key events to two known top-level surfaces in separate processes. It first focuses the user window through Wayfire. The two left buttons are then held during overlapping motion and keystrokes. The test checks both wlroots focus targets, the Wayfire active view and the event sequence observed by each fixture. The Chromium page records events in its title. An empty second-seat result is reported as a compatibility limitation. A reverse control requires Chromium to handle the default seat.

Observed with Wayfire 0.12.0 and wlroots 0.20.3 on 2026-12-31

| Default seat | Agent seat | Result |
| --- | --- | --- |
| GTK 3.24.52 | GTK 3.24.52 | Both delivered |
| GTK 3.24.52 | Qt 6.12.1 | Both delivered |
| GTK 3.24.52 | Chromium 159.0.8154.112 | Only GTK delivered |
| Chromium 159.0.8154.112 | GTK 3.24.52 | Both delivered |

In the Chromium trace the main connection advertised both seats and bound the default seat only. A separate GTK connection also bound the agent seat. Counting all bind calls in the process would overstate support.

The test bypasses normal Wayfire device routing and hit testing. It does not draw a second cursor or test physical hardware, live seat hotplug, multiple windows in one client, cross-window drag and drop, popup grabs, or XWayland. The installed skill still requires exactly one seat.
