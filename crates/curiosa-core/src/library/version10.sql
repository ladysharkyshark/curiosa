-- Videos that someone watched on the site itself. They are only marked, and not in the history.
CREATE TABLE watched_there (
    site TEXT NOT NULL,
    id TEXT NOT NULL,
    PRIMARY KEY (site, id)
) STRICT, WITHOUT ROWID;

-- When we last tried to read a site's own history.
CREATE TABLE watched_there_tried (
    site TEXT PRIMARY KEY,
    tried INTEGER NOT NULL
) STRICT;
