### Lists of videos: the start page, searches and creators.

recommended = Recommended
popular = Popular
newest = New

# Below the tab with new videos.
# -subscriptions-link (Element) - A link to the subscriptions.
new-of-subscriptions = Click { -subscriptions-link } to see just the videos from creators you follow.
-subscriptions-link = Subscriptions

# The first sentence is a heading.
no-recommendations = No recommendations yet. Sites recommend videos to people who are logged in. Once you log in to one, its recommendations appear here.
# $site (String)
recommends-with-login = { $site } only recommends videos to someone who is logged in.
see-popular = See what is popular
continue-watching = Continue watching
# $time (String) - Such as "18 min".
time-left = { $time } left

## At the end of a list

no-sites = There are no plugins, so there are no sites to show.
log-in-for-favorites = Log in to a site in the settings to see your favorites.
no-site-has-this = None of your sites has this list.
no-site-has-shorts = None of your sites has shorts. Plugins can add them, such as those for PornHub and RedGIFs. If you have those, update them in the settings.
all-sites-off = All sites are turned off in the settings.
# $sites (String)
loading-sites = Loading { $sites }…
that-is-everything = That's everything.
nothing-found = Nothing found.

## Videos that were made with AI

# $count (Number)
hidden-ai = { $count ->
    [one] 1 AI video is hidden.
   *[other] { $count } AI videos are hidden.
}
hidden-ai-creator = Their videos are hidden. This uploader is marked as AI.
# The first sentence is a heading.
hidden-ai-video = This video was made with AI. Your settings hide such videos.
show-hidden = Show them
mark-ai = Mark as AI
not-ai = Not AI
mark-uploader-ai = Mark uploader as AI
uploader-not-ai = Uploader isn't AI

## Facts about videos and creators

# $site (String)
on-site = On { $site }
# $count (Number)
# $short (String) - The same, such as "1.2K".
views = { $count ->
    [one] { $short } view
   *[other] { $short } views
}
# $percent (Number)
liked-by = liked by { $percent }%
# $ago (String) - Such as "3 days ago".
uploaded-ago = uploaded { $ago }
# $count (Number)
creator-videos = { $count ->
    [one] 1 video
   *[other] { $count } videos
}
# $count (Number)
# $short (String) - The same, such as "1.2K".
creator-subscribers = { $count ->
    [one] { $short } subscriber there
   *[other] { $short } subscribers there
}
gone-from-site = no longer on the site

## Search

search-hint = Search every site, or paste an address
address-unknown = This is not an address that Curiosa knows.
sort-by = Sort by
    .relevance = Relevance
    .newest = Newest
    .most-viewed = Most viewed
    .top-rated = Top rated
    .longest = Longest
filter-length = Length
    .any = Any
    .short = Up to 10 minutes
    .medium = 10 to 40 minutes
    .long = Over 40 minutes
filter-uploaded = Uploaded
    .any = Any time
    .day = Today
    .week = This week
    .month = This month
    .year = This year
filter-quality-any = Any
# $height (Number)
filter-quality = { $height }p and up
all-of-two = Both
all-of-more = All
clear-filters = Clear filters

# Says which filters a site doesn't have.
# $site (String)
# $what (String) - One of the next four, or several with "or" between them.
filter-missing = { $site } can't { $what }.
filter-missing-sort = sort like this
filter-missing-length = filter by length
filter-missing-uploaded = filter by upload date
filter-missing-quality = filter by quality
