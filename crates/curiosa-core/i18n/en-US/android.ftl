### What only the Android app says.

cant-start = Curiosa can't start
# $error (String)
cant-start-because = Curiosa can't start: { $error }.
# $error (String)
library-problem = Curiosa's library on this phone has a problem: { $error }.

share = Share
library = Library
show-less = Show less
show-all = Show all
show-comments = Show comments

# Below the buttons beside a short, where there is little room.
playlist-button = Playlist
show-options = Show the options
hide-options = Hide the options
mute = Mute
    .off = Unmute

## Settings

open-links = Open links to videos
    .details = On the page that opens, allow the addresses of each site, on some phones after "Add link". You can also share any link with Curiosa
something-wrong = If something doesn't work
log = Log
    .details = What Curiosa did, without titles or addresses. You can share it.
    .share = Share the log

about = About Curiosa
licenses = Licenses
    .details = Of the free software, fonts and icons inside the app

# Below "Lock Curiosa".
lock-on-phone = Asks for your fingerprint or the PIN of the phone at the start, and after a minute in other apps. It keeps others out of the app, but encrypts nothing
lock-needs-screen-lock = The phone has no screen lock. Set one up in Android's settings first.
# Below "Previews".
previews-on-phone = Hold a video in a list to play a bit of it without sound
play-preview = Play a preview

## What someone keeps

new-videos-appear = New videos of the creators that you follow appear here.
subscriptions-on-phone = Kept on this phone. A site only knows about them if you turn that on in its settings.
downloads-on-phone = Kept inside the app on this phone, where other apps don't find them. Uninstalling Curiosa deletes them.
delete-download-question = Delete this download? Its file is deleted too.
save-copy = Save a copy
    .done = Saved.
    .failed = The copy can't be written there.
# For the notification.
# $count (Number)
downloads-running = { $count ->
    [0] Downloading
    [one] Downloading 1 video
   *[other] Downloading { $count } videos
}

## For screen readers: what buttons without words do

drag-handle = Move
    .up = Move up
    .down = Move down
next-video = Next video

clear = Clear
close = Close
chosen = Chosen
remove-from-history = Remove from history
make-smaller = Make smaller
show-video = Show the video
video = Video
position = Position
show-controls = Show the controls
hide-controls = Hide the controls
player-menu = Quality, speed, and subtitles
ten-seconds-back = 10 seconds back
ten-seconds-forward = 10 seconds forward
fullscreen = Fullscreen
leave-fullscreen = Leave fullscreen

## The page of a site, and logging in there

in-lists = In lists
show-its-videos = Show its videos
    .details = On the start page and in searches
# $site (String)
login-on-page = Log in on { $site }'s own page, which opens here in the app.
# $site (String)
nobody-logged-in-there = Nobody is logged in to { $site } there. Log in first, and then try again.
token = Token
token-kept-on-phone = Curiosa keeps the token inside the app on this phone. Exports leave it out, and the plugin never sees it.
login-kept-on-phone = Curiosa keeps the login inside the app on this phone, but never your password. Exports leave it out, and the plugin never sees it.
im-logged-in = I'm logged in
log-in-above = Log in above. When the page shows your account, press the button.
webview-too-old = Android System WebView is too old for this. Update it, and then try again.
no-browser-app = There is no browser on this phone.
