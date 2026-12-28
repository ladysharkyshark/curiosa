#![doc = include_str!("../README.md")]

/// What a list shows of a video.
#[derive(Clone, Copy, Debug)]
pub struct Video {
    /// Its title.
    pub title: &'static str,
    /// Who uploaded it.
    pub creator: &'static str,
    /// A JPEG file, which is wide for videos and tall for shorts.
    pub picture: &'static [u8],
}

macro_rules! videos {
    ($($file:literal $title:literal $creator:literal)*) => {
        [$(Video {
            title: $title,
            creator: $creator,
            picture: include_bytes!(concat!("../pictures/", $file, ".jpg")),
        }),*]
    };
}

/// Ordinary videos.
pub const VIDEOS: [Video; 24] = videos! {
    "00" "Slow morning, window light" "Petal Pushers"
    "01" "The gardener stays late" "Green Thumbs"
    "02" "A whole night in the greenhouse" "Violet Hours"
    "03" "Red velvet, and only a few thorns" "Rose Madder"
    "04" "Sunbathing until the neighbors complain" "Goldie Bloom"
    "05" "Late checkout" "Petal Pushers"
    "06" "Shamelessly pink" "Stamen & Co."
    "07" "Nothing on but the morning dew" "The Night Jasmines"
    "08" "Hot, humid, and just how they like it" "Stamen & Co."
    "09" "Open wide for the bees" "Green Thumbs"
    "10" "The long way home" "Violet Hours"
    "11" "Two of them and one very small vase" "Rose Madder"
    "12" "Dark chocolate after midnight" "Goldie Bloom"
    "13" "Spotted at the flower show" "The Night Jasmines"
    "14" "In full bloom, and proud of it" "Rose Madder"
    "15" "Somebody teaches the tango, and it takes longer than anyone expected" "Slipper Club"
    "16" "Soft petals, quiet afternoon" "Petal Pushers"
    "17" "After the wedding, before the train" "Violet Hours"
    "18" "Pollinated by a stranger" "Goldie Bloom"
    "19" "Long legs, short stems" "Stamen & Co."
    "20" "Golden hour, nobody else around" "Green Thumbs"
    "21" "Strange, hairy, and gorgeous" "Slipper Club"
    "22" "Behind the potting shed" "The Night Jasmines"
    "23" "Freckles everywhere" "Slipper Club"
};

/// Short ones.
pub const SHORTS: [Video; 3] = videos! {
    "short-0" "Come closer" "Violet Hours"
    "short-1" "Those spots, though" "Slipper Club"
    "short-2" "Red dress, no plans" "Stamen & Co."
};

/// The picture of the first video, large enough to be one.
pub const LARGE: &[u8] = include_bytes!("../pictures/video.jpg");

/// Names of niches.
pub const NICHES: [&str; 5] =
    ["Slippers", "Tall stems", "Night bloomers", "Double petals", "Greenhouse"];

/// Comments, each with its author. A reply starts with an arrow.
pub const COMMENTS: [(&str, &str); 5] = [
    ("fern_gully", "The light in this one. Somebody knew what they were doing."),
    ("moss_boss", "> And it took them all morning."),
    ("bee_no_evil", "I came for the nectar and stayed for the plot."),
    ("compost_queen", "Which window is that? Asking for a friend who is a cactus."),
    ("aphid_free", "Watered. Would water again."),
];
