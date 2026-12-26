CREATE TABLE downloads (
    key INTEGER PRIMARY KEY AUTOINCREMENT,
    video INTEGER NOT NULL UNIQUE REFERENCES videos,
    at INTEGER NOT NULL,
    -- The finished file. Unfinished ones are next to it.
    file TEXT NOT NULL UNIQUE,
    max_height INTEGER,
    -- 0: waiting or running, 1: paused, 2: failed, 3: done.
    state INTEGER NOT NULL DEFAULT 0,
    -- Why it failed, in words.
    error TEXT,
    -- What is there so far, as JSON. Never an address, because it can have the user's IP address.
    saved TEXT,
    -- Of the finished file.
    height INTEGER,
    size INTEGER
) STRICT;
