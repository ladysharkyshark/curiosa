### Niches: subjects with videos of many creators, on sites that have them.

niches = Niches
follow = Follow
following = Following
find-niches = Find niches
search-niches = Search niches
niches-of-short = Niches of this short

# $count (Number)
niche-count = { $count ->
    [one] 1 niche
   *[other] { $count } niches
}

# In Shorts, while someone follows none. The first sentence is a heading.
follow-niches-for-shorts = Follow some niches. Then Shorts has more of what you like.
no-niches-followed = You don't follow any niches yet. Shorts takes videos from the ones that you follow.
no-site-has-niches = None of your sites has niches. The plugin for RedGIFs does. If you have it, update it in the settings.

## Facts about niches

# $count (Number)
# $short (String) - The same, such as "1.2K".
niche-members = { $count ->
    [one] { $short } member
   *[other] { $short } members
}
# $count (Number)
# $short (String) - The same, such as "1.2K".
niche-videos = { $count ->
    [one] { $short } video
   *[other] { $short } videos
}
