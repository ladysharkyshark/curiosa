-- Of the accounts that someone is logged in to. Never exported.
CREATE TABLE logins (
    site TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    premium INTEGER NOT NULL,
    -- What kind of browser they are from: 0 is Chromium, 1 is Firefox.
    engine INTEGER NOT NULL,
    -- As JSON. Whoever has them can use the account.
    cookies TEXT NOT NULL
) STRICT;
