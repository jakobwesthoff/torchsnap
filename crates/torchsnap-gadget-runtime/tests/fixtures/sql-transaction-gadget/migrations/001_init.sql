-- This Source Code Form is subject to the terms of the Mozilla Public
-- License, v. 2.0. If a copy of the MPL was not distributed with this
-- file, You can obtain one at https://mozilla.org/MPL/2.0/.

-- `items` takes the writes of a transaction the gadget leaves open.
-- A row in `control` asks the gadget for a behaviour the host test
-- cannot pass as an argument, such as a failing `enable()`.
CREATE TABLE items (id INTEGER PRIMARY KEY, name TEXT NOT NULL);
CREATE TABLE control (flag TEXT PRIMARY KEY);
