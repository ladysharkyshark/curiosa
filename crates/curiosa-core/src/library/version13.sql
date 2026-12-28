-- Niches that someone follows. The site doesn't know about it.
CREATE TABLE niches (
    site TEXT NOT NULL,
    id TEXT NOT NULL,
    name TEXT NOT NULL,
    picture TEXT,
    since INTEGER NOT NULL,
    PRIMARY KEY (site, id)
) STRICT, WITHOUT ROWID;
