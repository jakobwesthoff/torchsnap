# sdk-requests-gadget

Test fixture built on the gadget SDK. `start` runs a task that sleeps an
hour. The action `{"Fetch":"<url>"}`, the shortcut `ping` and the settings
action `fetch` each start a task that fetches a URL (the last two fetch
`http://127.0.0.1:1/`, which the host refuses at once). A finished fetch
writes `fetched` to the clipboard and answers `dismiss`. The settings action
`timer` starts a timer that writes to the clipboard once and reports a refusal
as its problem.

The manifest declares no website metadata, so the component imports
`requests` and not `website-metadata`, and the host has to enable it
without a website metadata capability.
