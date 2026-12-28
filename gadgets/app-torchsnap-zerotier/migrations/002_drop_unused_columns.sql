-- This Source Code Form is subject to the terms of the Mozilla Public
-- License, v. 2.0. If a copy of the MPL was not distributed with this
-- file, You can obtain one at https://mozilla.org/MPL/2.0/.

-- The gadget reads a remembered network's id and name only. The
-- snapshot held the network's MAC address and routes. The index
-- goes first, since SQLite refuses to drop an indexed column.
DROP INDEX idx_networks_last_seen;
ALTER TABLE networks DROP COLUMN first_seen;
ALTER TABLE networks DROP COLUMN last_seen;
ALTER TABLE networks DROP COLUMN last_status;
ALTER TABLE networks DROP COLUMN last_snapshot;
