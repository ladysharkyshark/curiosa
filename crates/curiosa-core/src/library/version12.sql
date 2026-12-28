-- Whether a video was only watched as a short. These have a part of their own in the history.
ALTER TABLE history ADD COLUMN short INTEGER NOT NULL DEFAULT 0;
