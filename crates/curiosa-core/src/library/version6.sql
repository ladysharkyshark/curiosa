-- Whether a site's list of new videos has those of this creator, as far as we know. Then they rarely
-- need a check of their own. Most of the old ones were copied from an account, and a check corrects
-- the others.
ALTER TABLE subscriptions ADD COLUMN in_feed INTEGER NOT NULL DEFAULT 0;
UPDATE subscriptions SET in_feed = 1;

-- When we last read a site's list of the new videos of everyone that someone follows there.
CREATE TABLE feeds (
    site TEXT PRIMARY KEY,
    -- If it never worked, there is none.
    checked INTEGER,
    -- Also if that failed.
    tried INTEGER NOT NULL
) STRICT;
