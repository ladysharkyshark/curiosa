-- As JSON, for logins that are a token instead of cookies. It has the only server that may get it.
ALTER TABLE logins ADD COLUMN token TEXT;
