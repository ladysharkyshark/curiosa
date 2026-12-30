# Decisions

What the owner of the project decided, and what was only chosen on the way. The technical choices are
in the table at the top of the [roadmap](../ROADMAP.md).

## Decided by the owner

**What is shown**

- The sites' split into straight, gay and trans is not shown, and isn't a filter. Search covers every
  section at once. A choice between women and men was considered, and isn't wanted for now.
- If a site only offers its safe-for-work catalogue, the app shows an error instead of those videos.
- What a site's search can't filter is said above the results.
- Sites don't take equal turns in lists, because small ones would be overrepresented. Larger sites get
  more places, toned down so that small ones don't disappear. Each site has "Less", "Normal" or "More" in
  its settings on top of that. The sections inside a site are still mixed evenly.

- "Recommended" shows the sites' own recommendations. Curiosa doesn't make any itself: without a site's whole
  database, it could only sort what it already fetched (2026-12-28). Don't suggest it again. The unfinished code stays
  on the branch `wip/41`.

**Accounts**

- Curiosa tells sites what someone watches and likes, and whom they follow, so that the sites can recommend
  better videos (2026-12-28). That includes shorts. Dislikes can wait. It never comments.
- Lewdex, PornHub and xHamster have that. RedGIFs has it for likes, creators and niches, but not for views.
- Except for likes on PornHub. The site refuses them from the owner's browser too, so Curiosa doesn't offer them
  (2026-12-28).
- Someone's own server has to use HTTPS. One Lewdex server is enough (2026-12-29).
- Lewdex is the owner's own project. If the plugin needs something from its API, suggest that there instead of working
  around it, so that it fits both.
- A login for XVideos isn't urgent (2026-12-28).
- Someone logs in with their normal browser, and Curiosa copies the cookies. It never sees a password.
  Android doesn't allow that, so there the site opens in Android's own WebView, inside Curiosa.
- A login is used for everything on that site: home, search and videos. Incognito never uses it. The one
  exception is xHamster's home, search and creator pages, because a login there hides the other
  sections. The owner was told about this exception and hasn't commented on it.
- Plugins that only work with an account must be possible, such as one for OnlyFans.

**Settings of plugins**

- A plugin describes its settings with a struct, Curiosa builds a page from it, and the plugin gets
  checked values. The login of a site is on the same page, not on a page for all accounts.
- A plugin can ask for the address of a server, such as someone's own Lewdex. It has to use HTTPS.
- Telling a site what was watched or liked, or who is followed, is optional.

**Checks such as Cloudflare's**

- Passing a check in the normal browser is fine. A browser inside the Linux app isn't wanted.
- Only the plan exists, and nothing should be built until a plugin needs it.

**Plugin repos** ([plan](plugin-repos.md))

- Updates of plugins install by themselves, once a day. The app asks first if a plugin wants to contact
  new hosts.
- Our own plugins are signed on the owner's computer for now. GitHub will do it (2026-12-29), once the owner
  gives it the key: [#55](https://github.com/ladysharkyshark/curiosa/issues/55).

**The app**

- The look is the green and pink one, in [design](design/README.md). Don't change its direction.
- Linux and Android look the same, and Android uses its native toolkit.
- The Android app is made like Obelus, the owner's music player, with its principles and decisions, but not
  its look. The [plan](android.md) adapts them.
- Automatic quality stays. It has to keep working on every site.
- When someone leaves a playing video, it goes on in a corner of the window.
  On Android, it also goes on in a small window above other apps when someone leaves the app.
- Replies to comments are collapsed at first.
- The start page has three tabs: what the sites recommend, what is popular, and what is new on the sites.
  Only the open one is loaded, and the last one is remembered. New videos of creators that someone follows
  stay in the subscriptions.
- Watched videos have a check mark in the top right corner of their picture, everywhere. As in Lewdex, a
  video counts as watched once it was at 90% of its length, also after skipping there, and stays so
  until it is deleted from the history. A video also has the mark if its site says that it was watched.
- Videos that were made with AI are hidden in every list, unless a setting says otherwise. Only what a site
  says and what someone marks by hand counts. Titles and names don't, because the owner finds that too
  fragile. Lewdex needs nothing for it. Nothing is deleted, and downloads stay visible.
- A video that is partly scrolled out of the window is cut off, not shrunk. A patched GStreamer is fine
  for that. Our own video sink isn't.
- Incognito exists, but nobody should put more work into it.
- Shorts are a page of their own: an entry in the menu on Linux, and the second of five buttons at the bottom
  on Android. They come from PornHub's Shorties and RedGIFs. RedGIFs is only there, not in Home or Search.
- Shorts are tall. Plugins leave out wide videos. PornHub's Shorties can be of any length, and its plugin has a
  setting for the longest.
- Shorts have a history of their own, so that they don't clutter the other one. Only those that someone watched
  to the end are in it.
- Niches stay, although only RedGIFs has them. Another site could use them later, such as Reddit, but that is only an
  idea. Before you build something that only one site needs, say what it costs.
- Shorts are mostly from what someone follows. RedGIFs' own recommendations aren't great, and depend on followed
  niches and creators anyway. A login there is welcome, but nobody needs one.
- The apps are in American English: "favorites", "color". Their text comes from Fluent files that Linux and
  Android share. Other languages may come later. How they work is in [text.md](text.md).

**Releases** ([how](releasing.md))

- The owner says yes before each release, so before the version on `master` is raised (2026-12-30). After that, it is
  built, signed and published by itself, without an approval on GitHub (2026-12-28). So the signing key is on GitHub,
  where anyone who can push to `master` could misuse it.
- A release signs the app that CI built and tested, instead of building it again. CI builds it without files of
  earlier runs (2026-12-29).

**The Flatpak** ([how it is made](flatpak.md))

- It isn't on Flathub. Each release on GitHub has the file.
- It updates itself from a signed repository on GitHub Pages, with a key that the owner makes.
- It doesn't copy logins from browsers like Chromium for now, because that needs the desktop's keyring.

**Development**

- Everything goes straight to `master`, without pull requests.
- The plugin interface may change freely until someone else wants to publish a plugin.
- New plans for the plugin interface are shown to the owner before they are built.
- Problems are found from logs, not by trying to repeat them on the real sites.
- HDR to SDR conversion is for later, and should use something that exists.

**Colors of videos on Linux**

- The app can correct them on desktops that show them wrong. In power saving mode it pauses, and people can also let it
  pause on battery. Only `power-profiles-daemon` is supported for that. Without it, the switch is grayed out and says why.
- Videos in HD that don't say which colors they use count as BT.709 in the app. In the video library, that guess is an
  option, and off.

## Chosen on the way

Nobody objected to these, but the owner didn't pick them either. They can change if there is a reason.

- The video tests disable Mesa's Wayland timestamps only for apps running directly in headless
  Weston. [Why, and when to remove this](video.md#delayed-pictures-in-headless-weston).
- History has one entry per video, and the last time counts.
- Each site has a switch for what is watched, one for likes and one for subscriptions. All are off until
  someone turns them on, as the owner decided for Lewdex.
- A like in the app is the site's own like, the thumb up, and not one of its favorites. xHamster has
  both, and the page with favorites only shows those.
- Subscribing and unsubscribing in the app does the same on the site. If the site can't be told, the app keeps the
  change and says so. Subscriptions from before the switch was on are not sent.
- One short fills the height, plays by itself and starts again at its end. Shorts are without sound at first, and
  after that as someone left it, whatever the sound of other videos is.
- PornHub's intro is skipped in Shorts and in ordinary videos, which the owner chose on 2026-12-29. A video without
  it must never lose its beginning, so the site's word for it isn't enough.
- Niches can be followed like creators, with or without a login. Of four shorts from a site with niches, three are
  from niches and creators that someone follows, and one is the site's own pick: "For You" with a login, and what
  is trending without one. Someone who follows nothing there gets only the site's pick.
- Shorts leaves out the ones that someone watched already. New videos in niches don't appear among the new
  videos of the subscriptions, because there would be far too many.
- Creators of a site that is only in Shorts, such as RedGIFs, aren't among the creators in the subscriptions, and
  nobody looks for their new videos (2026-12-29). The owner follows thousands there. Shorts still has videos of
  them, and their page still says that they are followed.
- On Android, what covers a short is small and fades out after 3 seconds, except for a thin line with the place. A
  tap brings it back, and the next one pauses. One button opens the options. The owner chose that from four
  sketches on 2026-12-29. On Linux nothing covers the video, because all of it is beside the short.
- "Comments and more", or the title on Android, opens the ordinary page of a short, which goes on
  from the same place. That doesn't bring it into the ordinary history.
- A site's share in lists is the logarithm of its number of videos: 5,000 videos beside 4 and 6 million get
  a bit more than half as many places as each of the others. "Less" halves the share, and "More" doubles
  it. Searches use the same shares, not the number of results. Favorites ignore the size, because it says
  nothing about how much someone saved there. A site that doesn't say its size counts as one million.
- Incognito refuses to add anything, but allows deleting. It is off at every start. Downloads are
  refused while it is on.
- Marks for AI: what someone says about a video counts most, then what the site says about the video, then
  the same for its uploader. One AI video says nothing about its uploader. A list says how many it hides,
  and those from the sites can show them. Deleting the history also deletes what the sites said.
- Exports leave out settings and logins, and have the marks that someone made by hand.
- The first check of a new subscription marks all present videos as old.
- Downloads: the best quality by default, 2 at once. At the same height, a file comes before HLS, and
  AV1 before H.264.
- What sites answer is kept on disk, because the owner asked for fewer requests. How long is in the
  roadmap, under "The core's API". Comments are not kept while the history is paused.
- The app lock only hides the app. It encrypts nothing.
- Android: links to videos open in Curiosa if someone allows it, and all other links stay in the browser. The share
  menu takes links to creators and niches too (2026-12-29).
- Android: version 14 and newer (2026-12-29). Downloads stay in the app's own folder, and the app lock
  uses the phone's fingerprint or PIN. Its bar at the bottom has Home, Shorts, Search, Subscriptions and Library. More
  is in the [plan](android.md).
- A new app first shows one page, on Linux and Android: that it is for adults, the sites with switches, and a button
  to go on (2026-12-30). Nothing asks the sites or looks for updates of plugins before that. The page only has sites
  that work without a login or a server. Only new libraries show it, so nobody sees it after an update.
- Correcting the colors is on from the start, and pausing on battery is off. The switches only show on desktops that need
  them, below "Playback and keys", because a tab of their own would be empty everywhere else.
