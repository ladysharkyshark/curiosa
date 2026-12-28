# Recommendations

The tab "Recommended" has a list that Curiosa makes on the device. Nothing about anyone's taste leaves it,
and the sites' own recommendations aren't used. The owner decided that, because those weren't reliable.

`library/taste.rs` keeps what is needed, and `recommend.rs` ranks. The second part knows no database and no
site, so it can be tested alone. An app calls `Core::recommend`, gives the details of a video to
`Playback::open`, and calls `Core::recommendation_shown` for each recommendation that was visible.

## What it knows

| Signal | Weight |
|---|---|
| A favourite on a site | 1 |
| In a playlist, except "Watch later" | 1 |
| Downloaded | 0.75 |
| Watched | Up to 0.5, for 5 minutes or half of the video. Only what played counts, not the position |
| Watched on the site itself, where we can read that | 0.25 |
| Someone follows the creator | 1, but all of them together at most half of everything else |
| Not interested | -1.5 |

A signal counts half after 120 days. Playlists don't get old. Videos that are hidden because of AI don't
count. Of each video, the title, creator, tags and performers are compared. Tags and performers come from
the page of the video, which is loaded when someone watches it.

Nothing is learned while incognito or while the history is paused. Deleting the history deletes what was
learned from it, and also the favourites, which come back when that page is opened. Logging out of a site
deletes what came from the account. What someone isn't interested in stays until they delete it in the
settings.

## What it can recommend

Every video of a list that the app loads is a candidate: popular, new, searches, creators, and the videos
that a site shows beside one that someone watches. No request is made for that. Only if a site had no list
for everyone in the last day, its popular videos are loaded, or the new ones if it has no popular ones.

A candidate is forgotten after 30 days, and there are at most 5000 of each site. New videos of followed
creators aren't recommended, because they are in the subscriptions.

## How it ranks

- Words and pairs of words from titles and tags are in one space, so that a tag finds a title. Creators and
  performers are compared by their name, also across sites. The code for words is from Lewdex.
- A word counts more if it is rare. How rare is only counted in lists for everyone. In someone's own videos,
  the words that matter most to them are frequent, and would count nothing.
- A candidate is as similar to a video as 0.6 × the cosine of their words, plus 0.4 if the site shows both
  beside each other.
- The list takes the best candidate, one after another. After each, the signals that it was similar to count
  less. So several tastes get their share, and the strongest doesn't fill the whole list.
- What was watched, saved or shown three times counts half. What is similar to something that someone isn't
  interested in counts less.
- Every fifth video is from the lists for everyone, so that someone also finds something new. There are at
  most 3 videos of a creator in 24, if there are enough others. The same title and length comes only once.
- With fewer than 5 videos that someone likes, the list is a mix of the ones for everyone, and says so.

A list has up to 240 videos, and stays the same for a day, until someone loads it again or deletes the
history. Every video says why it is there.

## Is it any good?

The example `taste` in `crates/curiosa-core/examples` hides each liked video in turn, and looks how high the
others would rank it among the popular and new ones. It only prints numbers. A median of 0.5 is chance, and
lower is better. Compare it before and after a change of the ranking, with the same library. It says nothing
about related videos, which count more in reality.

The weights are guesses, and weren't measured with a real library yet.

## Not done

- Looking for more by itself: a few slow searches a day for someone's tags, and the tags of older favourites
  ([#42](https://github.com/ladysharkyshark/curiosa/issues/42)). Until then, the list is only as varied as what
  someone opens.
- Sharing the code with Lewdex ([#43](https://github.com/ladysharkyshark/curiosa/issues/43)).
- Comparing pictures and sound, as Lewdex does. That needs the videos themselves, and thus far more requests.
