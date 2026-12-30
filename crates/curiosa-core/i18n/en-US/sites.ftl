### The sites in the settings: their plugins, repos and accounts.

all-sites = All sites
your-sites = Your sites
add-site = Add a site
plugins-from = Where plugins come from
plugin = Plugin
version = Version
account = Account

## What there is to say about a site

site-incompatible = Doesn't work with this version of Curiosa, and waits for an update
site-off = Turned off
site-needs-server = Needs the address of your server in its settings
site-needs-login = Needs a login in its settings
site-on = Is searched and shown
# For a site that has nothing else.
site-on-shorts = Is shown in Shorts
# This and the next two follow one of those above, after a period.
site-own-file = This is your own file, without updates
site-without-repo = It gets no updates, because its repository isn't in the list below
# $version (Number)
site-went-back = You went back from version { $version }, so it waits for a newer one

## Updates

update = Update
no-update = No update.
# $version (Number)
go-back-to = Go back to { $version }
# $version (Number)
# $wants (String) - One or both of the next two.
update-asks = Version { $version } is there. It also wants to { $wants }.
# $hosts (String)
update-connects = connect to { $hosts }, where your login would be sent too
# $hosts (String)
update-gets-media = get pictures and videos from { $hosts }
# $first (String)
# $second (String)
update-wants-both = { $first }, and to { $second }

## Where a plugin is from

plugin-from-app = It came with Curiosa
# $repo (String)
plugin-from = From { $repo }
plugin-from-file = Your own file
# $hosts (String)
plugin-connects = It may connect to { $hosts }

## Sites that can be added

no-repos = Add a repository below to find more sites.
no-other-sites = There are no other sites in the repositories below.
# Follows "From …" and a period.
offer-incompatible = It is for another version of Curiosa

## Installing and removing

# $name (String)
# $repo (String)
install-question = Install { $name } from { $repo }?
# $hosts (String)
install-connects = It may connect to { $hosts }. If you log in to the site, your login is sent there.
install-own-server = the server that you enter in its settings
install-nothing = nothing
# $hosts (String)
install-media = Pictures and videos come from { $hosts }.
# $key (String)
install-key = Its author's key is { $key }. Only updates with this key will be installed.
# $name (String)
remove-question = Remove { $name }?
    .details = That also logs you out of the site and deletes its settings. Your history, subscriptions, and playlists stay.

plugin-loads = Downloading and checking it…
plugin-installs = Installing it…
plugin-installed = Installed.
plugin-updates = Updating it…
plugin-updated = Updated.
plugin-goes-back = Going back…
plugin-removes = Removing it…
plugin-removed = Removed.

## Repos

repo-ours = From the makers of Curiosa
repo-yours = Added by you
# $count (Number)
repo-plugins = { $count ->
    [one] 1 plugin
   *[other] { $count } plugins
}
# $ago (String) - Such as "3 days ago".
repo-checked = Checked { $ago }
# $ago (String)
repo-tried = Tried { $ago }
repo-not-checked = Not checked yet
repo-address = Address of a Git repository
repo-warning = Only add addresses of people you trust. A plugin decides what Curiosa shows of its site.
repo-loads = Reading the repository…
repo-added = Added. If it has something new, you can install it above.
repo-removed = Removed. Sites that you installed from it stay, but get no updates. To undo this, add it again.

## Accounts

copy-subscriptions = Copy my subscriptions
log-out = Log out
# $paid (Bool)
logged-in = { $paid ->
    [true] Logged in, with a paid account
   *[false] Logged in
}
# $name (String)
# $paid (Bool)
logged-in-as = { $paid ->
    [true] Logged in as { $name }, with a paid account
   *[false] Logged in as { $name }
}
login-impossible = Curiosa can't log in to this site yet
login-needs-server = Enter the address of your server first
login-not-incognito = Not possible while incognito
make-token = Make a token
# $site (String)
make-token-where = Make a token for Curiosa in your account on { $site }
no-browser = No browser was found to copy a login from, such as Firefox or LibreWolf
# $browser (String)
copy-from = Copy from { $browser }
copy-login = Log in to the site in your browser, then copy the login from there
# $site (String)
asking-site = Asking { $site }…
paste-token = Paste the token here
# $site (String)
token-refused = { $site } doesn't accept this token. Copy it again, or make a new one.
account-needed = An account is needed.
account-optional = An account is optional.
token-kept = Curiosa keeps the token on this computer without encryption. Exports leave it out, and the plugin never sees it.
login-kept = Curiosa copies the login from your browser, and keeps it on this computer without encryption. Exports leave it out, and the plugin never sees it.
# $site (String)
# $browser (String)
nobody-logged-in = Nobody is logged in to { $site } in { $browser }. Log in to the site there, and then try again.
# $browser (String)
# $error (String)
login-not-read = Couldn't read the login from { $browser }: { $error }.
your-browser = your browser

## How many places a site gets in lists

# $site (String)
videos-from = Videos from { $site }
    .details = In lists with other sites. Normal depends on how many videos the site has
share-less = Less
share-normal = Normal
share-more = More

## What a site is told

# $name (String)
tell-watched = Tell { $name } what I watch
tell-watched-details = It then knows where you stopped. Nothing is sent while you're incognito
tell-views-details = A video counts as a view after 10 seconds of playing. Nothing is sent while you're incognito
# $name (String)
send-likes = Send my likes to { $name }
# $name (String)
send-likes-details = Videos then have a like button, and { $name } knows what you like. Nothing is sent while you're incognito
# $name (String)
send-subscriptions = Send my subscriptions to { $name }
# $site (String)
# $error (String)
not-told-subscription = Your account at { $site } didn't change. { $error }
send-subscriptions-details = When you subscribe or unsubscribe here, your account there does too. Nothing is sent while you're incognito
save-logs-out = Another server logs you out.
