### The settings, the lock and incognito.

privacy-tab = Privacy and backup
keys-tab = Playback and keys
about-tab = About

## Incognito

go-incognito = Go incognito
leave-incognito = Leave incognito
# The first sentence is a heading.
incognito = You're incognito.
    .details = Curiosa won't remember searches, videos, or positions. The sites and your provider still see your connection.
    .leave = Leave
incognito-changes = You're incognito. Changes here last until you leave.
incognito-sites = You're incognito. Turning sites on or off only lasts until you leave. Other changes here stay.
incognito-site = You're incognito. Changes of these settings last until you leave, and Curiosa uses no account.

## Privacy

privacy = Privacy
setting-lock = Lock Curiosa
    .details = Asks for a password at the start. It keeps others out of the app, but encrypts nothing
setting-lock-away = Lock again when I'm away
    .details = After 5 minutes in other windows, unless a video plays
setting-remember = Remember what I watch
    .details = For the history, and to continue where you stopped
setting-start-incognito = Start incognito
    .details = Every time Curiosa opens
no-statistics = Curiosa has no servers, and sends no statistics to anyone.

## The password of the lock

password = Password
password-yours = Your password
password-new = New password
password-again = The same again
password-wrong = That isn't the password.
password-different = The two passwords are different.
password-help = Nobody can recover it if you forget it.
password-set = Set password
lock-off = Turn off the lock
    .help = Then Curiosa opens without a password.
unlock = Unlock
# $error (String)
lock-not-changed = The lock couldn't be changed: { $error }.

## Backup

backup = Backup
export = Export
    .details = Subscriptions, niches, playlists, history, and AI marks in one file, which everyone can read who gets it
    .done = Exported.
# $error (String)
export-failed = The export failed. { $error }
# $error (String)
export-not-written = The file can't be written. { $error }
import = Import
    .details = Adds to what is here. Nothing is replaced
# $history (Number)
# $subscriptions (Number)
# $niches (Number)
# $playlists (Number)
imported = New in the history: { $history }. New subscriptions: { $subscriptions }. New niches: { $niches }. New in playlists: { $playlists }.
# $error (String)
import-failed = The import failed. { $error }
# $error (String)
import-not-read = The file can't be read. { $error }

## Deleting

delete = Delete
delete-everything = Delete everything
    .question = Delete everything that Curiosa remembers? You can't undo that. An export brings it back.
setting-delete = Everything Curiosa remembers
    .details = History, playlists, subscriptions, and what you marked as AI
deleted-everything = Deleted. Curiosa remembers nothing now.
# $error (String)
deleted-not-everything = Not everything is deleted. { $error }
mistake-in-curiosa = That failed because of a mistake in Curiosa.

## Playback

playback = Playback
setting-quality = Quality
    .details = Automatic follows your connection where the site can do that
setting-colors = Correct video colors
    .details = Your desktop shows most videos in slightly wrong colors. Correcting them uses more power. Changes apply from the next video
setting-colors-saving = Pause in power saving mode
    .details = While your power profile is set to save power
    .missing = Needs power-profiles-daemon, which isn't running on this computer
setting-colors-battery = Pause on battery
    .details = Whenever the computer isn't plugged in
    .missing = This computer has no battery
setting-previews = Previews
    .details = Play a bit of a video without sound while the mouse is over it
setting-hide-ai = Hide AI videos
    .details = In every list, if the site says so or you marked them. Nothing is deleted
setting-folder = Folder
setting-download-quality = Quality
    .details = Automatic takes the best that there is
setting-at-once = At the same time
    .details = Downloads that run together

## About Curiosa

about = About Curiosa
    .details = Its version, its source code, and the licenses of what is inside
# $version (String)
about-version = Version { $version }
news = What is new
    .details = The changes in each version
source-code = Source code
    .details = Curiosa is free software under the Apache License 2.0
report-problem = Report a problem
    .details = On GitHub, where everyone can read it
report-security = Report a security problem
    .details = Only the people who work on Curiosa can read it
licenses = Licenses
    .details = Of the free software, fonts and icons inside the app
    .open = Show
    .help = Click one to read its license.

## Keys

keys = Keys
key-space = Space
key-tab = Tab
key-escape = Esc
key-does-play = Play or pause
key-does-skip = Back or forward 10 seconds
key-does-volume = Volume
key-does-shorts = Previous or next one, in Shorts
key-does-mute = Mute
key-does-fullscreen = Fullscreen
key-does-speed = Slower or faster
key-does-next = Next video of a playlist
key-does-load = Load a list again
key-does-playlist = Add to a playlist
key-does-incognito = Go or leave incognito
key-does-lock = Lock
key-does-tab = Go to the next button in the settings
key-does-help = Show these keys
