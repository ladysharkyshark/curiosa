DELETE FROM videos WHERE
    NOT EXISTS (SELECT 1 FROM history WHERE video = videos.key)
    AND NOT EXISTS (SELECT 1 FROM playlist_videos WHERE video = videos.key)
    AND NOT EXISTS (SELECT 1 FROM subscription_videos WHERE video = videos.key)
    AND NOT EXISTS (SELECT 1 FROM downloads WHERE video = videos.key)
    AND NOT EXISTS (SELECT 1 FROM favourites WHERE video = videos.key)
    AND NOT EXISTS (SELECT 1 FROM not_interested WHERE video = videos.key);
DELETE FROM creators WHERE
    NOT EXISTS (SELECT 1 FROM videos WHERE creator = creators.key)
    AND NOT EXISTS (SELECT 1 FROM subscriptions WHERE creator = creators.key);
