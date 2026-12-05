;; This Source Code Form is subject to the terms of the Mozilla Public
;; License, v. 2.0. If a copy of the MPL was not distributed with this
;; file, You can obtain one at https://mozilla.org/MPL/2.0/.

;; A component that exports the interfaces of the gadget API 0.7.0, the
;; minor before this host's, as a gadget built against that WIT package
;; does, among them the ones a later minor removed. It imports nothing,
;; so the import gate lets it through and the export check is what
;; refuses it, with "made for an older version of Torchsnap". The
;; instances are empty: the export names alone decide the refusal.
(component
  (instance $lifecycle)
  (instance $messaging)
  (instance $tasks)
  (instance $setting-events)
  (instance $shortcuts)
  (export "torchsnap:gadget/lifecycle@0.7.0" (instance $lifecycle))
  (export "torchsnap:gadget/messaging@0.7.0" (instance $messaging))
  (export "torchsnap:gadget/tasks@0.7.0" (instance $tasks))
  (export "torchsnap:gadget/setting-events@0.7.0" (instance $setting-events))
  (export "torchsnap:gadget/shortcuts@0.7.0" (instance $shortcuts))
)
