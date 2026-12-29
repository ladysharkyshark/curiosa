### What someone keeps on this device: history, subscriptions, playlists and downloads.

## History

pause-history = Pause history
continue-history = Continue history
history-paused = The history is paused. What you watch now is not added to it.
delete-history = Delete history
    .question = Delete the whole history? You can't undo that. Subscriptions and playlists stay.
delete-shorts-history = Delete shorts
    .question = Delete all shorts from the history? You can't undo that. Other videos stay.
search-history = Search your history
history-empty = Videos that you watch appear here.
shorts-history-empty = Shorts that you watch to the end appear here.
history-nothing-found = Nothing in your history has these words.
watched = Watched
today = Today
yesterday = Yesterday
# $day (Number)
weekday = { $day ->
    [1] Monday
    [2] Tuesday
    [3] Wednesday
    [4] Thursday
    [5] Friday
    [6] Saturday
   *[7] Sunday
}
# $month (Number)
month = { $month ->
    [1] January
    [2] February
    [3] March
    [4] April
    [5] May
    [6] June
    [7] July
    [8] August
    [9] September
    [10] October
    [11] November
   *[12] December
}
# $month (String)
# $day (Number)
date = { $month } { $day }
# $month (String)
# $day (Number)
# $year (Number)
date-with-year = { $month } { $day }, { $year }

## Subscriptions

no-subscriptions = You don't follow anyone yet. The pages of videos and creators have a button to subscribe. Then their new videos appear here.
mark-all-seen = Mark all as seen
nothing-new = Nothing new
# $count (Number)
new-videos = { $count } new
seen = Seen
# $count (Number)
creators = { $count ->
    [one] 1 creator
   *[other] { $count } creators
}
subscriptions-are-local = Kept on this computer. A site only knows about them if you turn that on in its settings.

## Playlists

watch-later = Watch later
playlist-name = Name of the playlist
# $count (Number)
playlist-videos = { $count ->
    [one] 1 video
   *[other] { $count } videos
}
favorites-from = From your accounts on the sites
play-all = Play all
shuffle = Shuffle
download-all = Download all
delete-playlist = Delete playlist
    .question = Delete this playlist? You can't undo that.
playlist-empty = This playlist is empty. The page of every video has a button to add it.
playlist-drag = Drag a video by its dots to move it.

## Downloads

pause-all = Pause all
resume-all = Resume all
resume = Resume
open-folder = Open folder
show-file = Show file
downloads-empty = The page of every video has a button to download it.
downloads-queue = In the queue
downloads-finished = Finished
delete-file = Delete the file
    .question = Delete the file too?
    .keep = Only remove it from the list

download-state-waiting = Waiting
download-state-starting = Starting
download-state-interrupted = No connection. It continues by itself
download-state-finishing = Joining its parts into one file
download-state-paused = Paused
download-state-finished = Finished

# These three are put together, such as "640 MB of 1.9 GB in 1080p, 3 min left".
# $received (String)
# $size (String)
download-of = { $received } of { $size }
# $what (String)
# $height (Number)
download-in-quality = { $what } in { $height }p
# $what (String)
# $time (String)
download-with-time = { $what }, { $time } left
# $what (String)
# $size (String)
download-with-size = { $what }, { $size }

disk-full = The disk is full.
# $error (String)
download-not-written = Couldn't write the file: { $error }.
# $site (String)
# $error (String)
download-failed = The download from { $site } doesn't work: { $error }.
