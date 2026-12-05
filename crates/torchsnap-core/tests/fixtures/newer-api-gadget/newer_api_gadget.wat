;; This Source Code Form is subject to the terms of the Mozilla Public
;; License, v. 2.0. If a copy of the MPL was not distributed with this
;; file, You can obtain one at https://mozilla.org/MPL/2.0/.

;; A component that imports `torchsnap:host/requests` of a track the host
;; does not have yet, as a gadget built against a later WIT package does.
;; `cancel` has the signature the host has today and `cancel-everything`
;; is a call no host has. The host's linker has no such instance, and the
;; import gate reads the version in its name: a newer one than the host's,
;; so the gadget needs a newer Torchsnap, which the user is told to update.
(component
  (import "torchsnap:host/requests@0.999.0" (instance
    (export "cancel" (func (param "request" u64)))
    (export "cancel-everything" (func))
  ))
)
