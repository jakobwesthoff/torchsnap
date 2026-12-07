-- This Source Code Form is subject to the terms of the Mozilla Public
-- License, v. 2.0. If a copy of the MPL was not distributed with this
-- file, You can obtain one at https://mozilla.org/MPL/2.0/.

-- `items` takes the rows a task writes while it holds its transaction.
CREATE TABLE items (id INTEGER PRIMARY KEY, name TEXT NOT NULL);
