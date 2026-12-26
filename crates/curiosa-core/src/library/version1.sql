-- Times are in milliseconds, except `duration` and `uploaded`, which are in seconds like the sites'.

CREATE TABLE creators (
    key INTEGER PRIMARY KEY,
    site TEXT NOT NULL,
    id TEXT NOT NULL,
    name TEXT NOT NULL,
    avatar TEXT,
    UNIQUE (site, id)
) STRICT;

CREATE TABLE videos (
    key INTEGER PRIMARY KEY,
    site TEXT NOT NULL,
    id TEXT NOT NULL,
    title TEXT NOT NULL,
    thumbnail TEXT,
    duration INTEGER,
    height INTEGER,
    uploaded INTEGER,
    creator INTEGER REFERENCES creators,
    -- Whether the site no longer has it.
    gone INTEGER NOT NULL DEFAULT 0,
    UNIQUE (site, id)
) STRICT;
CREATE INDEX videos_creator ON videos (creator);

CREATE TABLE pictures (
    video INTEGER PRIMARY KEY REFERENCES videos ON DELETE CASCADE,
    bytes BLOB NOT NULL
) STRICT;

CREATE TABLE history (
    video INTEGER PRIMARY KEY REFERENCES videos ON DELETE CASCADE,
    at INTEGER NOT NULL,
    position INTEGER NOT NULL DEFAULT 0,
    -- 0: barely started, 1: in the middle, 2: finished.
    state INTEGER NOT NULL DEFAULT 0
) STRICT;
CREATE INDEX history_at ON history (at, video);

CREATE TABLE subscriptions (
    creator INTEGER PRIMARY KEY REFERENCES creators,
    since INTEGER NOT NULL,
    -- When we last looked for new videos.
    checked INTEGER
) STRICT;

CREATE TABLE subscription_videos (
    creator INTEGER NOT NULL REFERENCES subscriptions ON DELETE CASCADE,
    video INTEGER NOT NULL REFERENCES videos,
    -- Orders them, the newest highest.
    rank INTEGER NOT NULL,
    -- 0: older than the subscription, 1: new, 2: seen.
    state INTEGER NOT NULL,
    PRIMARY KEY (creator, video)
) STRICT, WITHOUT ROWID;
CREATE INDEX subscription_videos_video ON subscription_videos (video);
CREATE INDEX subscription_videos_rank ON subscription_videos (rank) WHERE state > 0;

CREATE TABLE playlists (
    key INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL
) STRICT;
INSERT INTO playlists (key, name) VALUES (1, 'Watch later');

CREATE TABLE playlist_videos (
    playlist INTEGER NOT NULL REFERENCES playlists ON DELETE CASCADE,
    video INTEGER NOT NULL REFERENCES videos,
    position INTEGER NOT NULL,
    PRIMARY KEY (playlist, video)
) STRICT, WITHOUT ROWID;
CREATE INDEX playlist_videos_position ON playlist_videos (playlist, position);
CREATE INDEX playlist_videos_video ON playlist_videos (video);

CREATE TABLE settings (
    key INTEGER PRIMARY KEY CHECK (key = 1),
    json TEXT NOT NULL
) STRICT;
