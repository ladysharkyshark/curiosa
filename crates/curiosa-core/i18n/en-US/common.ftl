### Words that many pages have, and small parts for others.

## Buttons

add = Add
back = Back
cancel = Cancel
change = Change
check-now = Check now
checking = Checking…
copy-link = Copy link
create = Create
# The dots say that there is a question first.
delete-ask = Delete…
download = Download
install = Install
load-again = Load again
log-in = Log in
# $site (String)
log-in-to = Log in to { $site }
open = Open
pause = Pause
play = Play
remove = Remove
rename = Rename
save = Save
search = Search
subscribe = Subscribe
subscribed = Subscribed
try-again = Try again

## Pages, and what is on them

comments = Comments
downloads = Downloads
favorites = Favorites
history = History
home = Home
playlists = Playlists
quality = Quality
settings = Settings
shorts = Shorts
sites = Sites
speed = Speed
subscriptions = Subscriptions
subtitles = Subtitles
videos = Videos

loading = Loading…

## Lists of names: "a and b" and "a, b, and c", or the same with "or"

# $first (String)
# $last (String)
and-two = { $first } and { $last }
# $start (String) - All but the last one, with commas.
# $last (String)
and-more = { $start }, and { $last }
# $first (String)
# $last (String)
or-two = { $first } or { $last }
# $start (String) - All but the last one, with commas.
# $last (String)
or-more = { $start }, or { $last }

## Times

# $minutes (Number)
minutes = { $minutes } min
# $hours (Number)
hours = { $hours } h
# $hours (Number)
# $minutes (Number)
hours-and-minutes = { $hours } h { $minutes } min

# $count (Number)
years-ago = { $count ->
    [one] 1 year ago
   *[other] { $count } years ago
}
# $count (Number)
months-ago = { $count ->
    [one] 1 month ago
   *[other] { $count } months ago
}
# $count (Number)
weeks-ago = { $count ->
    [one] 1 week ago
   *[other] { $count } weeks ago
}
# $count (Number)
days-ago = { $count ->
    [one] 1 day ago
   *[other] { $count } days ago
}
# $count (Number)
hours-ago = { $count ->
    [one] 1 hour ago
   *[other] { $count } hours ago
}
# $count (Number)
minutes-ago = { $count ->
    [one] 1 minute ago
   *[other] { $count } minutes ago
}
just-now = just now

## Numbers. They have at most one decimal.

# $count (String)
thousands = { $count }K
# $count (String)
millions = { $count }M
# $count (String)
billions = { $count }B
# $size (Number)
kilobytes = { $size } KB
# $size (Number)
megabytes = { $size } MB
# $size (String)
gigabytes = { $size } GB
