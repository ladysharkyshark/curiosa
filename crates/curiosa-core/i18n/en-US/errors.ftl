### What went wrong, and what helps. `$error` and `$detail` are technical details in English.

## Sites

# $site (String)
no-plugin = There is no plugin for { $site }, or it is turned off.
# $site (String)
no-server = Enter the address of your { $site } server in the settings first.
# $site (String)
logged-out = Log in to { $site } in the settings to see this.
# $site (String)
login-expired = Your login for { $site } doesn't work anymore. Log in again in the settings.
# $site (String)
timed-out = { $site } took too long to answer.
# $site (String)
# $error (String)
plugin-fails = The plugin for { $site } doesn't work: { $error }.
# $site (String)
unsupported = { $site } doesn't offer this.
# $site (String)
not-found = { $site } doesn't have this. It may be deleted or private.
# $site (String)
blocked-age = { $site } wants to verify your age, which Curiosa can't do. Whether it asks depends on where you connect from.
# $site (String)
blocked-safe-for-work = { $site } only shows its safe-for-work videos here. That depends on where you connect from.
# $site (String)
blocked-region = { $site } doesn't show this in your country.
# $site (String)
blocked-challenge = { $site } wants to check that you're not a robot. Trying again later may help.
# $site (String)
login-required = { $site } only shows this with an account.
# $site (String)
premium-required = { $site } only shows this with a paid account.
# $site (String)
# $detail (String)
site-changed = { $site } has changed, and its plugin needs an update ({ $detail }).
# $site (String)
server-too-old = Your { $site } server is too old for this plugin. Update the server, then try again.
# $site (String)
too-many-requests = { $site } got too many requests from you. Wait a bit.
# $site (String)
# $status (Number)
site-problem = { $site } has a problem right now (error { $status }).
# $site (String)
# $status (Number)
request-refused = { $site } refused the request (error { $status }).
# $site (String)
not-connected = Couldn't connect to { $site }. Check your internet connection, or try again later.
# $site (String)
offline = Couldn't connect to { $site }, because there was no internet connection. Connect to the internet, then try again.
# $site (String)
too-large = { $site } sent too much data.
# $site (String)
# $what (String)
not-allowed = The plugin for { $site } wanted something that it may not do ({ $what }).
# $name (String) - A site or a creator.
# $why (String) - A whole sentence.
not-checked = { $name } couldn't be checked. { $why }

# $site (String)
# $time (String) - One of the next two.
site-break = { $site } refused Curiosa's requests, so Curiosa doesn't look for new videos there for { $time }.
# $count (Number)
for-minutes = { $count ->
    [one] a minute
   *[other] { $count } minutes
}
# $count (Number)
for-hours = { $count ->
    [one] an hour
   *[other] { $count } hours
}

## What came of copying subscriptions. These follow each other.

# $count (Number)
copied = { $count ->
    [0] You follow everyone here already.
    [one] You follow 1 more creator here now.
   *[other] You follow { $count } more creators here now.
}
# $count (Number)
copied-niches = { $count ->
    [one] You follow 1 more niche here now.
   *[other] You follow { $count } more niches here now.
}
copied-nobody = Nobody new could be copied.
# $site (String)
# $lists (String) - Such as "channels and pornstars".
copied-without = The { $lists } that you follow are missing: { $site } has changed, and its plugin needs an update.
# $why (String) - A whole sentence.
copied-some = Some are missing. { $why }

## Settings of plugins

setting-gone = The plugin doesn't have this setting anymore.
setting-wrong-kind = The plugin doesn't take this.
# $min (Number)
# $max (Number)
setting-number = Enter a whole number from { $min } to { $max }.
setting-text = This is too long, or has characters that don't belong here.
setting-address = This isn't an address. It looks like https://example.com or https://192.0.2.1:8443.
setting-not-https = The server needs HTTPS. Otherwise, others in the network could read your login.
setting-login = The address can't have a user name or password in it. Log in below instead.
# $error (String)
not-saved = This couldn't be saved: { $error }.

## Plugins and the repos that they come from

# $name (String)
plugin-other-key = The plugin for { $name } is signed with another key than before. Either its author has a new key, or it isn't from them. Only if you're sure that it is, remove the plugin and install it again.
# $name (String)
plugin-changed = The plugin for { $name } isn't the file that its author signed. It may be damaged, or somebody changed it.
# $name (String)
# $error (String)
plugin-signature = The plugin for { $name } isn't signed correctly ({ $error }). Only its author can fix that.
# $name (String)
# $error (String)
plugin-mismatch = The plugin for { $name } isn't what its repo says ({ $error }). Only its author can fix that.
# $name (String)
plugin-incompatible = The plugin for { $name } is for another version of Curiosa.
index-too-new = This repo is for a newer version of Curiosa. Update the app to use it.
# $error (String)
index-mistake = This repo has a mistake that only its owner can fix: { $error }.
address-invalid = This isn't an address. It has to start with https://.
address-not-https = The address has to start with https://.
address-extra = The address can't have a login, or anything after a question mark or hash sign.
address-not-a-repository = Use the address of the repository's main page, such as https://github.com/OWNER/REPO.
repo-known = This repo is in the list already.
# $name (String)
repo-file-missing = A file for { $name } is missing. The address may be wrong, or the repo is private.
# $name (String)
# $what (String)
repo-not-allowed = { $name } wanted something that it may not do ({ $what }).
# $name (String)
repo-not-offered = The repo has no plugin for { $name } that fits this version of Curiosa.
# $name (String)
# $version (Number)
repo-older = The repo has an older plugin for { $name } than version { $version }, which you had already.
# $name (String)
comes-with-app = The plugin for { $name } comes with Curiosa. You can only turn it off.
# $name (String)
not-installed = The plugin for { $name } isn't installed.
# $name (String)
no-earlier = There is no earlier plugin for { $name }.
# $name (String)
update-gone = This update for { $name } isn't there anymore.
# $name (String)
# $error (String)
plugin-not-saved = The plugin for { $name } couldn't be saved: { $error }.
plugins-unavailable = Plugins can't be installed here.
# $name (String)
blocked-other-author = You have a plugin for { $name } by someone else. This one could use your login there, so remove the other one first.
# $name (String)
blocked-not-ours = The plugin for { $name } should be one of Curiosa's own, but isn't signed by us.
# $name (String)
blocked-own-file = You have a file of your own for { $name }. Delete that first, and restart Curiosa.
# $file (String)
# $error (String)
file-fails = { $file } doesn't work. { $error }
