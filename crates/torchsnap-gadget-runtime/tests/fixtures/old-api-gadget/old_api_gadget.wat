;; This Source Code Form is subject to the terms of the Mozilla Public
;; License, v. 2.0. If a copy of the MPL was not distributed with this
;; file, You can obtain one at https://mozilla.org/MPL/2.0/.

;; A component that imports an instance of the gadget API 0.1.0, as a
;; gadget built against that WIT package does. The host's linker has no
;; such instance, so instantiating it fails with the linker error that
;; the host turns into "made for an older version of Torchsnap".
(component
  (import "torchsnap:gadget/clipboard@0.1.0" (instance
    (export "write-text" (func (param "text" string)))
  ))
)
