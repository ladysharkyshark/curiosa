# How the sites behave

What was learned about the sites, mostly on 2026-12-26. Sites change, so check before you rely
on it. The roadmap has more, under steps 2, 3 and 6.

## Testing with the real sites

Prefer saved pages, made-up sites and the log. The owner asked not to spend time on repeating problems on
the real sites. Someone who reports a problem can send the log, which [using.md](using.md) explains.

If a real request is needed:

- Ask the owner first if it needs a login, because that uses their account. Without one, tests may run on their
  computer as often as needed (2026-12-28). Cloud machines usually can't reach the sites at all.
- Go slowly, and stop at the first refusal, robot check or age check. Find out why before you try again. PornHub refused everything
  after some dozens of quick requests.
- To find out whether a site blocks us or we made a mistake, look whether its own page can do the same in an ordinary
  browser on the same connection. The owner allows opening it in theirs. It is no use to wait many minutes after each
  refusal and then send the same again.
- Only one agent tests a site at a time.
- Only read. Never open an address that changes something in an account. The one exception is
  `--example login` with `send`, which needs the owner's word each time.
- Report no titles, names, addresses or numbers from an account, and not which section it uses.

These tools keep to that, and print nothing private:

| Tool | For |
|---|---|
| `--example check` | Every function of the plugins. With `--shorts`, only what the page with shorts and the niches need. With `--video SITE ID`, only this video, and with `--creator SITE ID`, only this creator |
| `--example login` | Everything that needs a login. The pause and the number of loads can be set. With `send`, it likes a video and follows someone, and takes that back |
| `--example ai` | The daily look at the lists of AI videos, and what a search hides then |
| `--example outline` | How a page is built, for writing plugins. Only tags, classes and keys |
| `--example download` | One download from each site, also a long one, and with an interruption |
| `crates/curiosa/live-test.sh` | The whole app |

They are in `crates/curiosa-core/examples`, except for the last. Each explains itself at the top of its file.

New code that can't read a page should log how that part is built, with `ids`, `shape` or `json_shape`.
It must never log names, titles, whole addresses or secrets.

## Finding out why a site refuses us

One log with `curiosa=debug` should be enough. After an answer like 403, it has:

- The time until the headers came. A site that waits on purpose looks different from a slow connection. The
  lookup of the name has a line of its own.
- Numbers for connections and servers, instead of addresses. So it shows if only one server refuses, or only
  new connections.
- The names of the cookies that were sent and set, and of the headers.
- The page that came: words that point to a check, its scripts, its title and its first words. Without the
  title and words if someone is logged in. Words with digits and what someone searched for are a `*`.

On 2026-12-28, PornHub answered 2 of 6 requests from the owner's phone with a 403 and a page of 20 kB, without
a login. Both took 5.6 seconds, and the others about one. Firefox on the same phone and connection had no
problem, and neither did the app in an emulator on the same VPN. Without a login, the app looked like Chrome 149
on Linux until then, which was old and never compared with the real one. A run without a login on the day
before was refused too, while runs with a login from Firefox weren't. So that is the likely reason, and since
2026-12-28 the app looks like Firefox without a login. Whether that helps on the phone isn't known yet. In the
emulator, 8 pages and a video at 1080p worked, and no headers took longer than 0.6 seconds.

## Both

- Where someone connects from matters. From one connection, PornHub showed only its safe-for-work
  catalogue, and xHamster asked for the visitor's age.
- The addresses of MP4 files contain the visitor's IP address. Never log, save or share them.
- Neither showed a Cloudflare check.

## Looking like a browser

A login is sent with the TLS, HTTP/2 and headers of the kind of browser that it came from. On 2026-12-27
the real Firefox 162.0.2 from nixpkgs was compared with `wreq-util` 0.2.1, which ends at Firefox 151 and
says macOS by default. Besides the version and the system, two ciphers, two groups, the order of the
headers, `Accept-Language` and the priority of HTTP/2 streams differed. `firefox.rs` in `curiosa-core` now
has the values of the real one, and its tests compare them.

To renew them for a newer Firefox:

1. Write a small TLS server on this computer, with a certificate from a CA of your own. Let it save the
   first record before the handshake, which has the ciphers and extensions, and then the HTTP/2 frames.
2. Add the CA to an empty Firefox profile with `certutil` from `nixpkgs#nss.tools`, set
   `network.dns.localDomains` to the name of the server, and open it with `firefox --headless`.
3. Compare with what the app's client sends to the same server.

`chromium.rs` does the same for logins from Chrome and its relatives. On 2026-12-28 Chrome for Testing 159 was
compared with `wreq-util`'s Chrome 149. Besides the version, the place and value of `Accept-Encoding`, `Accept`
and the priority of HTTP/2 streams differed. Those are fixed. The new signatures with ML-DSA and the extension
0xca34 are still missing, because the TLS library doesn't have them. To renew it, start Chrome with
`--host-resolver-rules="MAP look.test 127.0.0.1" --ignore-certificate-errors`, and open the server from above.
The names and versions of its brands are different each time.

Requests that a script of a page would send look like that since 2026-12-28: everything that isn't a GET, and those
with `X-Requested-With` or `Accept: application/json`. Before, all of them looked as if someone had typed the
address. `http.rs` has the headers, as recorded with a small page on this computer.

Another difference that is left: every page looks as if someone typed its address, without a `Referer`, and so
do pictures.

While the app runs, the cookies that a site sets for someone who is logged in stay from call to call, as in
a browser. Requests without a login start without any, and look like Firefox.

## PornHub

- Thumbnail addresses expire, so the library keeps the pictures of its videos. The picture servers want a
  `Referer`.
- There is one HLS playlist per quality. `adaptive.rs` joins them.
- There are two kinds of HLS servers. Those with `.m4s` parts want a `Referer`. Those with `.ts` parts also
  want a `User-Agent`, and otherwise answer 410. Which one answers is luck, so test HLS several times.
  From Android, with the name of its HTTP library as `User-Agent`, all nine streams of a video got 410.
  With Firefox's name they play.
- The parts of the two kinds don't fit together, so an interrupted download has to wait for the same kind. On
  2026-12-29 the page named the other one in 8 of 14 tries, and once 4 times in a row.
- Addresses of files and HLS work for an hour. The same video of 30 minutes in 720p came with about 0.5 MB/s
  as a file, and 5 MB/s as HLS.
- Who someone follows is in three lists: models, pornstars and channels.
- Ordinary users have their uploads at `/users/NAME/videos/public`, the newest first, 48 on a page, in
  `ul#moreData`. Checked on 2026-12-29, without a login, with three users who had videos and three who had none.
  - `/users/NAME/videos` isn't that list. It has a few videos of each kind, among them favorites and
    watched ones.
  - No link leads to the next page. `#moreDataBtn` has the number of pages in its `onclick`, also on later
    pages. `?page=2` works, and past the last page there is a 404.
  - The cards name the channel of an uploader, not the user. Every date was "56 years ago", so there is none.
  - Without videos there is a `p.empty` instead of the list.
  - The number of videos on the profile can be much higher than what the list has: 2,518 and 720 for one of them.
- `/subscriptions` has the videos of everyone that the account follows, the newest first, 35 on a page, and
  says how old each is. The plugin reads it as `new-videos`. So no request for each creator or video is
  needed. Ages are rough, such as "Yesterday".
- It answers 403 to the pages of creators, while videos and a browser on the same connection still work.
  That began after the subscriptions had been checked 4 at a time, and came back with one check in 10
  seconds. The cause isn't proven. The number of requests for pages of creators is likely, and how the
  app looked, see below, may add to it.
- On 2026-12-29, the same check ran for 90 minutes with a login, at one creator in a minute, and nothing was
  refused: 143 loads, 60 of them redirects. It ended there, before every creator was looked at. So this
  pace works, and the number of quick requests stays the likely cause.
- The list of a model's videos is at `/model/NAME/videos`, the newest first. With `?o=mr`, it redirects there, and
  that costs a second load.
- Lists that someone sees only with a login end with `button#moreDataBtnStream`, whose `data-maxpage` says how many
  pages follow, or have no such button. Nobody has tried it for followed channels or favorites, because the
  lists that were read fit on one page.
- So `checks.rs` reads `/subscriptions` first, up to 3 pages, until it finds a video that it knows. The
  creators in it get a check of their own only once a week, one in a minute. After a refusal, it asks for
  no creators for 1 to 24 hours. What someone opens by hand still goes out.
- The start page's lists are `/video?o=ht` ("Hottest") for popular, and `/video?o=cm` for new, and both
  with `/gay` in front. `o=mv` has the most viewed of all time.
- On 2026-12-27, `live-test.sh --home` ran once without a login. Recommended and popular came, and then new
  got a 403, for both sections. Those were the fifth and sixth page within about 35 seconds, two at a time.
  With a login, 12 pages with 15 seconds between them had worked earlier that day, and new was among them.
  So the pace is the likely reason, but the missing login could be too. The plugin now loads one section
  after the other, and stops at a refusal. That wasn't tried on the real site.
- `/recommended` and `/gay/recommended` have the site's own recommendations for an account, in
  `#recommendedListings`, with pages. The plugin reads them for someone who is logged in. That worked
  on the real site on 2026-12-29, for two pages of both.
- They are empty if someone turned them off, and for a browser that hasn't accepted all cookies
  (`cookieConsent`). The app sends a copy of that browser's cookies, so after accepting them someone has to
  log in to the app again. Several addresses under `/recommended/` change the account, so don't open them.
- For everyone else, the plugin reads the front page, whose list `#singleFeedSection` goes on with
  `/video?page=2`, and `/gayporn`, which is built the same.
- Accepting cookies is probably saved in the account too, through `/user/log_user_cookie_consent`, and may reset its
  recommendations everywhere. So the app must never do that by itself.
- Pages of videos are loaded with the login only when someone opens or downloads a video. The site could
  count them as watched. For a new picture address they are loaded without it, one at a time.
- AI videos are allowed. Its help pages ban deepfakes, and don't say that a video has to be marked.
  On 2026-12-27, without a login:
  - On a video's page, `.categoriesWrapper` links to the category `Ai`. Only one such page was opened.
  - Its number is 2421, but `/video?c=2421` redirects to a search. No list of the category was found.
    The address `/video/search?search=ai` of that link is also used by tags and suggestions, so only the
    link in `.categoriesWrapper` counts.
  - `i.ph-icon-ai` says that an uploader was generated using AI. In lists, it is in `.usernameWrapper`,
    beside `.usernameWrap`. On a video's page, it is in `.userRow`. On a channel's page, it is only in the
    `h1`, and the cards there don't even name the channel. All uploaders with it were channels. The pages of
    models weren't looked at.
  - Of 31 results for "ai generated", 18 had the icon in one look and 24 in another. In the first, 7 had
    neither it nor AI in the title or the uploader's name.
  - Titles can have the name Ai, which is a common one, so that word alone proves nothing.
- With all of that, one slow run on the real site with a login on 2026-12-27 was not refused: the list of
  new videos, the page of a creator and a video. It was too short to say what happens with more requests.

### Telling it what someone does

Read on 2026-12-28 in the site's pages and scripts, and tried on the same day with a login, at least 10 seconds
between two loads.

| | |
|---|---|
| Subscribing, and taking it back | Works. Read again after both |
| Report of a view | 200 and `"ok"`. That doesn't prove that it counted |
| Watch history | Works, 3 pages read |
| Like | **The site itself refuses it.** 429, each of 3 times on 2 videos, and also for the button in a real Firefox |

- **The plugin has no likes for that reason**, and the owner doesn't want more tries. The rest about likes is here in case
  the site repairs them.
- What was changed for the like, without success: the headers of a script instead of an opened page, `__m`,
  `X-SVVT: 1` after a reported view, and the token of the same page whose view was reported, with the text of the
  body exactly as the site's script writes it. A real Firefox sent the same headers to a local server, apart from
  their order and `TE`.
- **A refused like still leaves something behind.** The video is then in the account's `/likedvideos`, although its
  own page says that it isn't liked. So look there after a test. That page takes one out with
  `GET /likedvideos/delete?id=NUMBER&type=video`, with `data-video-id` as the number. Its button at the top clears the
  whole list, so never send that one.
- The page of the Shorties likes with `POST /shorties/rate?value=1&current=…&vkey=…&token=…`, without a body, and with
  `X-Request-Token`. That got a 200 with `[]`, but the Shortie wasn't liked afterwards, and wasn't in `/likedvideos`.
- The site's script sends two headers with a like: `__m` with the number of the account, from `liuIdOrNull` on the
  page, and `X-SVVT: 1` if that page has reported its view.
- **Opening a video's page with a login puts it into the watch history**, before any view is reported. So the
  setting for reporting views doesn't keep a video out of it.
- The watch history is at `/users/NAME/videos/recent`, in `ul#moreData`. `#videosContainer` is only its heading. The
  next pages come from `POST …/recent/ajax?o=mr&page=2`, and `#moreDataBtn` says how many there are.
- Every page has one token for all of these. `WIDGET_RATINGS_LIKE_FAV` on a video's page is JSON with that
  token, the addresses and how it is now.
- **Like:** `POST /api/v1/video/rate?token=…` with JSON. `userVotedVideoDetail` is 1 for a like, 0 for a dislike,
  and `null` or -1 for neither. The button sends the same again to take it back, so find out first how it is.
  Likes have a list of their own, `/likedvideos`. Favorites are separate, at `/video/favourite`.
- **Subscribe:** there are three addresses, for users and models, for pornstars, and for channels, and each has
  numbers of its own. So take `data-subscribe-url` or `data-unsubscribe-url` from the button on the creator's
  page, and send an empty `POST`. `data-subscribed` says how it is now. The answer has `"success": "PASS"`. Pages of channels
  have such buttons for other channels too.
- The menus of videos in lists subscribe with a `GET`. So never open those addresses for something else.
- **Views:** `vcServerUrl` in the player's settings, `/svvt/add?…`, is signed. The page loads it once
  after 10 seconds of playing. Shorties have one each in their list.
- **Intro:** most videos start with the site's animated logo, on black, with its sound. Looked at on 2026-12-29:
  95 of 100 Shorties, and 40 of 50 ordinary videos. It is the same everywhere, also for tall videos. The video starts
  3.10 to 3.18 seconds after the start of an MP4 or HLS stream, once 3.23, so the plugin says 3.25.
  `phIntroLength` in the script variable `VIDEO_SHOW` of a video's page is 3 or 0. It was right for 59 of 60, and
  once said 3 without an intro. So the core always compares the sound too. The list of the Shorties only
  has `intro`, which is true for nearly all, also without one.
- When the page closes, it also sends `POST /utils/reportTimeWatched` with the parts that were watched. That has
  the number of the account in it. The plugin doesn't do that.
- `etahub.com` gets statistics while a video plays, without the account.

### Shorties

Looked at on 2026-12-28, without a login. The plugin worked then on the site itself, with 5 seconds between
requests.

- `/shorties` has the first ones as JSON in a script (`JSON_SHORTIES`), with their streams. They are ordinary
  videos: their IDs work on the page of a video, and with comments.
- More come from `/shorties/get` with `orientation`, `token`, `offset` and `seed`. The token is in `data-token` on
  the page, and the numbers in `ddOffset` and `ddSeed`. It wants the page's cookies. A request without them got a
  403, so the plugin loads the page first in every call.
- The first answer after the page often has the same offset that was sent. That isn't the end, and the next page
  has other videos. Only `isEmpty` and an answer without videos are.
- `orientation=gay` has the gay section, with the token of the same page. Trans has no list of its own.
- All pages had only tall videos. Some entries say that an MP4 file is wide, which is wrong, so the plugin doesn't
  look at that. Many are longer than a minute.

## xHamster

- The addresses of videos are scrambled. The constants come from yt-dlp and change now and then. If all
  videos fail at once, look there first.
- MP4 files redirect to servers under `ahcdn.com`.
- Addresses of files and HLS work for 3 to 4 hours.
- With a login, an address without a section, such as `/newest`, redirects to the section that was opened
  last. So the plugin asks for search, creators, popular (`/best/weekly`) and new (`/newest`) without a
  login.
- `/?straight=`, `/gay` and `/shemale` open their section with any login, and switch the account to it, as
  the site's own menu does. The owner is fine with that. The front pages with a login are the
  recommendations: they stay much the same from one load to the next, and share nothing with those without
  a login, which are new each time. The plugin loads one after another, because the account has only one
  section at a time.
- Lists that are loaded with a login say which videos the account watched (`isWatched`), but most are
  loaded without it. So the app reads `/my/watch-history` (48 on a page) once, then only up to
  what it knows, at most twice a day and when someone opens the subscriptions. It keeps the IDs for the
  marks.
- Favorites and related videos can be shorts, at `/shorts/ID`. `/videos/ID` leads there, so the plugin uses the
  same ID and address for both. The page is built in another way: all about the short is in
  `layoutPage.momentProps`, and the comments are in `layoutPage.commentsProps`. The streams are where those of
  videos are, but weren't scrambled. Nobody has looked at how the site likes them, so they have no button for that.
- Some favorites have no address and no pictures at all, only `icon`. They are probably deleted or hidden, so the
  plugin leaves them out.
- Uploaders can be `creators`, `pornstars`, `channels` or ordinary `users`. The page of a user can be for
  friends only.
- AI videos have the category `AI` (`/categories/ai`). On 2026-12-27, without a login, both AI videos that
  were opened had it in `videoTagsComponent.tags`, with the slug `ai` and `isCategory`. Both also had the
  label `[data-role="ai-notice"]`. `aiNoticeComponent` in the JSON was empty, so don't use it.
- `/categories/ai/newest` has the newest ones first, and more at `/categories/ai/newest/2`. So do the same
  addresses below `/gay` and `/shemale`. The list is in `pagesCategoryComponent.trendingVideoListProps`,
  and the number of pages in `pagesCategoryComponent.paginationProps`. A page has about 47. On 2026-12-28,
  two pages of the straight section went back 18 hours, and one page of each other section 5 days or more.
  The app reads them once a day, until 9 of 10 on a page are known, and at most ten pages of each. It stops
  at the first refusal. On 2026-12-28, the first look read all ten in 99 seconds without being refused, and
  found 1376 videos. Older ones are still not known after that. A search for "ai" then hid 21 of 140.
- Nothing in its lists says that a video is AI. Of 45 videos in the category, 21 had no AI in the title or
  the uploader's name.
- When a search finds nothing, it shows unrelated videos and doesn't say so.
- Telling it what someone does was tried on 2026-12-28 with a login, once: a like, a subscription to a creator, and
  taking both back. All of it worked, and the site's pages said so afterwards:
  - All of it is a `POST` with JSON to `/api/front/…`, with the header and cookie that comments need too. A 403
    with `extras.showCaptcha` means a check for humans.
  - **Like:** `rating/rate` with `entityModel`, `entityId` and `isLike`, and `rating/undo-video` with `videoId`.
    `ratingComponent.ratingModel.state` is 1 for a like, -1 for a dislike and 2 if nobody can rate it. Favorites
    are separate.
  - **Subscribe:** `subscribe/entity` with `entityModel`, `entityID` and `state`. The first two are in
    `subscribeButtonProps` on the page of a creator or channel, and in `displayUserModel` on that of a user. That
    the site takes ordinary users is a guess.
  - **Views:** the page only keeps a history by itself if nobody is logged in. Loading a video's page with a
    login puts it into `/my/watch-history` at once, so the plugin sends nothing more.

## XVideos

Looked at on 2026-12-28, without a login, from about 60 pages with 10 seconds or more between them. The site
never refused, and showed no robot check or age check.

- It has a straight, a gay and a trans section. Each address has the videos of only one, without any cookie:
  `/` and `/new/1`, `/gay` and `/gay/1`, `/trans` and `/trans/1`. A search takes `typef=gay` or
  `typef=shemale`. Pages count from 0, so the second one is 1. So the plugin loads three pages for each list.
- `/best` leads to the last month that is over, such as `/best/2026-11`, and only exists for the straight
  section. For the others, popular is a search for "gay" or "trans" with `sort=views&datef=week`. Without a
  word, the search finds nothing.
- `/best` comes from a newer version of the site, and its HTML is built differently.
- The links in lists can have more between the ID and the title, such as `/video.ID/123/0/title`. Any title
  works, because the site redirects to the right one. A missing video is a 404.
- Lists only say how old a video is if they are sorted by date or have a filter for it.
- A search only has steps for the length, and none for everything below 10 minutes. The plugin leaves
  out what is shorter than 3 minutes then. The longest age is 6 months, and the best quality 1080p and more.
- A creator's videos are JSON at `/channels/NAME/videos/new/0`, with 36 on a page. It mixes the
  sections of someone who has videos in several. Channels are linked as `/NAME`, and `/channels/NAME` is the
  same page. The addresses of their pictures expire after about 3 hours.
- Some pictures in lists have `THUMBNUM` in their address, where a script puts one of the numbers in
  `data-thumbs`, or any. The plugin takes the first, or 1.
- Comments need the number of the video from its page, and come 10 at a time. The next page needs the IDs of
  all that came before (`loaded_ids`), or it starts again from the top.
- One HLS playlist has all heights, so automatic quality works. The MP4 files are small, 240p and 360p. Both
  expire after 3 hours, and subtitles after one. The servers want no `Referer`.
- The settings in a video's page (`window.xv.conf`) have the visitor's IP address, so never log them.
- AI videos have the category `ai` in `window.wpn_categories` on their page. The category `trans_ai` beside it
  doesn't count, and tags are the uploader's.
- Nothing in lists says that a video is AI, except for the category `/c/AI-239`, which has no gay or trans
  version. Use it in its usual order, without a filter. Then all 81 videos on three of its pages had AI in the
  title or the uploader's name, and both that were opened had the mark. The first pages have videos of the last
  days, and page 9 has older ones.
- With a filter or by date, the category also has ordinary videos: of 27 on a page, up to 10 had no AI in their
  title or uploader this week, and by date 19 of 24. Of six such videos that were opened, one had the mark.

## RedGIFs

Looked at on 2026-12-28, without a login. The plugin worked then on the site itself.

- Everything comes from a JSON API at `api.redgifs.com/v2`. It wants a token from `auth/temporary`, which lasts 24
  hours. The plugin keeps it for 23, and gets a new one at a 401.
- `gifs/search` with `type=g` and `order=trending` goes on without words to search for. `users/NAME/search` has a
  creator's videos, and `order=new` the newest first. A second page of `trending` repeats some of the first, and
  the core leaves those out.
- Lists have the size of each video, its length, its files and who made it. So playing one needs no more requests.
  Many are wide, and the plugin leaves those out.
- The HD files are H.264 with up to 1080 x 1920. The plugin has the SD file only if there is no other.
- Most videos have no title. The plugin uses the description, the tags or the name of the creator.
- No page with terms could be read, so it isn't known what they say about apps.

### Niches

- There are about 1,900. `niches/search` lists them with `order=subscribers`, and takes words with `query`. A
  niche is at `niches/ID`, and its videos at `niches/ID/gifs`, where `order=hot` changes from day to day. From 35 to
  95% of the videos in a niche are tall.
- A list names the niches of its videos in a part of its own, `niches`. Videos in a niche are in about 5. Of the ones
  that are trending, more than half are in none.
- IDs of niches are case-sensitive. Names can have spaces around them.

### Login

Written from what the website's script does. The plugin was tried with a real account on 2026-12-29, and all of
it worked.

- `www.redgifs.com/auth/signin` opens the form straight away, after a notice about privacy and the question
  about the age. Plugins can't name such an address yet, so the app opens the start page, where the icon of a person
  leads there. The form has a check by Cloudflare that wants a tap.
- The website logs in with Kinde at `auth2.redgifs.com`. A cookie there keeps the login, for the path
  `/oauth2/token` only, so the app has to ask Android's web view for the cookies of exactly that address. That is what
  `login-addresses` is for.
- The plugin asks that address for a token, as the website does. Its `client_id` is in the website's
  script, and the same for everyone. If every login fails with 400, look there whether it changed.
- The API takes the `id_token` as the bearer token. Without it, `feeds/for-you`, `niches/following` and
  `/v1/me/follows` answer 401.
- That token lasts one hour. `expires_in` says 24, but that is for the `access_token`.
- `niches/following` has `page` and `pages`. More than 400 niches came on one page, so it still isn't known whether
  it takes `page` as other lists do.
- Each use of the cookie answers with a new one, which lasts 28 days. The old one still worked 10 minutes and
  about 60 uses later. Longer wasn't tried.
- **Followed creators end at 2,000,** also on the website. `/v1/me/follows` has only their names, and
  `/v2/me/following` has names and pictures too. With `count=2000` all come in one request, and a second page
  is then a 400. Its `total` says 2,000 too, but
  `following` in `/v1/me` has the real number. Nothing else says whether someone follows a creator.

### Telling it what someone does

Read in the website's scripts, and tried with a real account on 2026-12-29. Likes, followed niches and taking both
back work, and so do followed creators.

- **Creators:** `PUT /v1/me/follows/NAME` with `source`, `source_id` and `position`, and `DELETE` without a body.
  The plugin sends both without a look at the list, because that ends at 2,000. A second `PUT` or `DELETE`
  gets a 204 too and changes nothing. `following` in `/v1/me` shows a few seconds later if one arrived.
- **Niches:** `POST` and `DELETE /v2/niches/ID/subscription`, both without a body.
- **Likes:** `PUT /v2/gifs/ID/like` with the same fields as for creators and `context`, and `DELETE` with `context`.
- No video says whether someone likes it. `/v2/likes` is a list of the IDs of all liked ones. The plugin
  keeps it for 10 minutes.
- It isn't known what happens if a like or a niche is sent twice. So the plugin first looks whether it is like
  that already.
- **Views:** `POST /v2/metrics/gifs` when a video starts, and `/v2/metrics/gif-playback` when it stops. They
  don't have the token, only the name of the account in the body. The plugin sends neither, because it isn't known
  whether they change anything for the account.

## Lewdex

Someone's own server, so nothing here can block us. Its `docs/api.md` describes the API that the plugin
uses.

- The plugin needs Lewdex 0.3.1 or newer. With an older one, the login says so.
- A video's ID is the server's, or its path until the server has read a new file. Copies of a file can
  have the same ID. What that should mean isn't decided in Lewdex, so don't build anything on it.
- Performers and studios are only names that the search can filter by.
- It has no list of popular videos, on purpose: it keeps no view counts, and a list by likes could give
  away single votes. The newest ones are a search without words, sorted by date.
- Nothing says that a video is AI, except for a tag that someone gave it. Tags are only on a video's own
  page, not in lists.
- Previews are animated WebP pictures. They, the pictures and the files need the login.
- Files are played and downloaded as they are, so they can be of any kind. Lewdex converts nothing.
- The saved pages in `plugins/lewdex/tests` are from a test server with made-up videos.
