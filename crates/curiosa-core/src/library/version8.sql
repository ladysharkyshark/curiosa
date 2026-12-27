-- Whether someone got far enough for the video to count as watched. It stays so.
ALTER TABLE history ADD COLUMN watched INTEGER NOT NULL DEFAULT 0;
-- State 2 is the end. Positions are in milliseconds, and lengths in seconds.
UPDATE history SET watched = 1
    WHERE state = 2 OR position >= (SELECT duration * 900 FROM videos WHERE key = video AND duration > 0);
