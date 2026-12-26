-- When we last looked for new videos of a creator, also if that failed.
ALTER TABLE subscriptions ADD COLUMN tried INTEGER;
UPDATE subscriptions SET tried = checked;

-- Sites that refused our requests, until when we leave them alone, and how many times in a row.
CREATE TABLE refusals (
    site TEXT PRIMARY KEY,
    until INTEGER NOT NULL,
    count INTEGER NOT NULL
) STRICT;
