-- Where plugins come from. The first is ours, and can be removed like the others.
CREATE TABLE plugin_repos (
    address TEXT PRIMARY KEY,
    -- The last index that could be read, as JSON.
    contents TEXT,
    -- When we last looked, also if that failed.
    checked INTEGER,
    -- When to look again.
    due INTEGER NOT NULL DEFAULT 0,
    -- Why the last look failed, in words.
    problem TEXT
) STRICT;
INSERT INTO plugin_repos (address) VALUES ('https://github.com/ladysharkyshark/curiosa-plugins');

-- Plugins from repos. One that comes with the app is only here once something else is known of it.
CREATE TABLE plugins (
    site TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    -- The only key that updates can be signed with.
    author TEXT NOT NULL,
    -- The address of the repo that it is from, which can be gone.
    repo TEXT NOT NULL,
    -- The highest version that was ever installed.
    highest INTEGER NOT NULL,
    -- The version that someone went back to, and the one that they left, which is skipped.
    went_back INTEGER,
    skipped INTEGER,
    -- Why its last update was refused, in words.
    problem TEXT
) STRICT;

CREATE TABLE plugin_files (
    site TEXT NOT NULL REFERENCES plugins ON DELETE CASCADE,
    version INTEGER NOT NULL,
    -- The version of the plugin interface that it is for.
    api TEXT NOT NULL,
    -- As JSON.
    site_hosts TEXT NOT NULL,
    media_hosts TEXT NOT NULL,
    -- Whether it isn't installed, because someone has to agree to new hosts first.
    waiting INTEGER NOT NULL,
    PRIMARY KEY (site, version)
) STRICT, WITHOUT ROWID;
