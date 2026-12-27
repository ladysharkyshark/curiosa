-- What sites answered, so that they are not asked for the same again. Never has addresses of streams.
CREATE TABLE answers (
    key INTEGER PRIMARY KEY,
    site TEXT NOT NULL,
    -- As JSON, such as the words of a search.
    question TEXT NOT NULL,
    -- Of this page. Empty for the first one.
    cursor TEXT NOT NULL,
    -- What plugin it is from, as a hash.
    plugin INTEGER NOT NULL,
    -- When the first page of the list came. All pages get old together.
    at INTEGER NOT NULL,
    until INTEGER NOT NULL,
    -- As JSON.
    answer TEXT NOT NULL,
    UNIQUE (site, question, cursor)
) STRICT;

-- Goes up when answers that are still on their way must not be kept, such as after logging out.
CREATE TABLE answers_state (
    key INTEGER PRIMARY KEY CHECK (key = 1),
    round INTEGER NOT NULL
) STRICT;
INSERT INTO answers_state VALUES (1, 0);
