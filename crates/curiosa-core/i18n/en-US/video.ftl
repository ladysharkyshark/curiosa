### The page of a video, and the player.

related = Related
# Before the names of performers.
with = With
add-to-playlist = Add to playlist
new-playlist = New playlist
# $playlist (String)
in-playlist = In { $playlist }
like = Like
liked = Liked

# Opens the ordinary page of a short.
short-more = Comments and more

## The button to download it

download-waits = Waiting to download
# $percent (Number)
download-progress = Downloading, { $percent }%
download-runs = Downloading
download-ends = Almost downloaded
download-resume = Resume download
download-again = Download again
downloaded = Downloaded

## Comments

loading-comments = Loading comments…
more-comments = Show more comments
no-comments-yet = Nobody has written anything yet.
# $site (String)
no-comments = { $site } has no comments on this.
# $count (Number)
show-replies = { $count ->
    [one] Show 1 reply
   *[other] Show { $count } replies
}
# $count (Number)
hide-replies = { $count ->
    [one] Hide the reply
   *[other] Hide the replies
}
# $count (Number)
likes = { $count ->
    [one] 1 like
   *[other] { $count } likes
}

## The player

watch-anyway = Watch anyway
# $time (String)
continued-from = Continued from { $time }
start-over = Start over
playing = playing
paused = paused
# $position (String)
# $length (String)
position-of = { $position } of { $length }
subtitles-on = Subtitles on
subtitles-off = Subtitles off
on = On
off = Off
automatic = Automatic
# $name (String) - Such as "Automatic" or "Automatic AV1".
# $height (Number) - What it chose by itself.
automatic-now = { $name }, { $height }p
original = Original
# $height (Number)
height = { $height }p
# $speed (Number)
speed-times = { $speed }×

## Why a video doesn't play

play-missing-plugin = A part of GStreamer is missing. Install Curiosa again, or start it with Nix.
play-not-wayland = Videos only work on Wayland.
play-display = The compositor can't show the video.
play-refused = The site didn't send the video. Its address may have expired, so try again.
play-connection = The connection to the video broke.
play-unsupported = There is no decoder for this video. Try another quality.
play-damaged = The video is damaged. Try another quality.
play-other = The video stopped because of a problem.
