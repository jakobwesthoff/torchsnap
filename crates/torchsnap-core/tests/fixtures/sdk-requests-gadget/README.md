# sdk-requests-gadget

Test fixture built on the gadget SDK. `start` runs a task that sleeps an
hour. The action `{"Fetch":"<url>"}` and the shortcut `ping` each start a
task that fetches a URL (the shortcut fetches `http://127.0.0.1:1/`, which
the host refuses at once). A finished fetch answers `dismiss`.

The manifest declares no website metadata, so the component imports
`requests` and not `website-metadata`, and the host has to enable it
without a website metadata capability.

A settings page action answers one effect by its name: `problem` reports
a problem ("it broke"), `refresh` asks to search again, `dismiss` dismisses,
`blank` shows a blank message and `two-messages` shows two messages. Any
other name answers nothing.
