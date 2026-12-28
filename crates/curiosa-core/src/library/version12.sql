-- What the page of a video said, to learn what someone likes. Gone together with the video.
CREATE TABLE tags (
    video INTEGER NOT NULL REFERENCES videos ON DELETE CASCADE,
    tag TEXT NOT NULL,
    PRIMARY KEY (video, tag)
) STRICT, WITHOUT ROWID;
CREATE TABLE performers (
    video INTEGER NOT NULL REFERENCES videos ON DELETE CASCADE,
    name TEXT NOT NULL,
    PRIMARY KEY (video, name)
) STRICT, WITHOUT ROWID;

-- How long it really played, without what was skipped. Nobody knows it for old videos, so this guesses.
ALTER TABLE history ADD COLUMN played INTEGER NOT NULL DEFAULT 0;
UPDATE history SET played = min(position, 300000) / 2;

-- What someone saved on the sites, as far as we know.
CREATE TABLE favourites (
    video INTEGER PRIMARY KEY REFERENCES videos,
    at INTEGER NOT NULL
) STRICT;

-- What someone never wants to see in the recommendations again.
CREATE TABLE not_interested (
    video INTEGER PRIMARY KEY REFERENCES videos,
    at INTEGER NOT NULL
) STRICT;

-- For what someone likes too. Rows without a title are from before, and the site is asked once more.
ALTER TABLE watched_there ADD COLUMN title TEXT;
ALTER TABLE watched_there ADD COLUMN creator TEXT;

-- Videos that some list had, which can be recommended.
CREATE TABLE candidates (
    key INTEGER PRIMARY KEY,
    site TEXT NOT NULL,
    id TEXT NOT NULL,
    -- As JSON.
    item TEXT NOT NULL,
    -- When a list had it last.
    seen INTEGER NOT NULL,
    -- Whether that list is the same for everyone, so that it says nothing about someone.
    everyone INTEGER NOT NULL,
    -- In how many lists of recommendations it was visible.
    shown INTEGER NOT NULL DEFAULT 0,
    -- Only for some, because the addresses expire.
    picture BLOB,
    UNIQUE (site, id)
) STRICT;
CREATE INDEX candidates_seen ON candidates (site, seen);

-- Beside which videos of the library the site shows them.
CREATE TABLE related (
    candidate INTEGER NOT NULL REFERENCES candidates ON DELETE CASCADE,
    video INTEGER NOT NULL REFERENCES videos ON DELETE CASCADE,
    PRIMARY KEY (candidate, video)
) STRICT, WITHOUT ROWID;
CREATE INDEX related_video ON related (video);
