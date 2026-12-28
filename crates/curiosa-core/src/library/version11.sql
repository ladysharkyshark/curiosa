-- What is known to be made with AI, so that it can be hidden. A row is for a video or a creator.
CREATE TABLE ai_marks (
    site TEXT NOT NULL,
    of_creator INTEGER NOT NULL,
    id TEXT NOT NULL,
    -- Whether the site says so.
    found INTEGER NOT NULL DEFAULT 0,
    -- What someone decided, which counts more: 1 for AI, and 0 for not AI.
    by_hand INTEGER,
    PRIMARY KEY (site, of_creator, id)
) STRICT, WITHOUT ROWID;

-- When we last tried to read a site's list of videos that were made with AI, and whether that ever
-- worked.
CREATE TABLE ai_lists (
    site TEXT PRIMARY KEY,
    tried INTEGER NOT NULL,
    worked INTEGER NOT NULL DEFAULT 0
) STRICT;
