# bad-prefix-gadget

Test fixture built on the gadget SDK. `start` runs a task that sleeps an
hour and the gadget describes the prefix `bad`, which the host refuses
because it starts and ends with a letter. The start fails after a request
began.
