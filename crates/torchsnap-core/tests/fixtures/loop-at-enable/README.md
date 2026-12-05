# loop-at-enable

Test fixture built on the gadget SDK. Its `start` loops forever, so the
host's `enable` runs until the time limit or until the host cuts it.
Unlike `loop-at-start`, which loops while the component is instantiated,
this fixture loops inside the guest's `enable` export, after the instance
is in the slot.
