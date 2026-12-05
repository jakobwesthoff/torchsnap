# images-gadget

Test fixture written against the WIT directly, without the SDK. Its view
`pictures` shows two images by key and sends their bytes with its first
tree: `small` (3 bytes) and `large` (one byte over the 8 MiB one image
may have). The SDK would never send `large`, so the fixture stands for a
gadget that does not use it: the host must keep `small` and refuse
`large`.
