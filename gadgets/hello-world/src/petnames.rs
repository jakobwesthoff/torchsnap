// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Petname Generator & Fuzzy Search
//
// Generates deterministic "adjective-animal" names and
// ranks them against a query with the launcher's matcher.
// =========================================================

use torchsnap_gadget_sdk::prelude::*;

use crate::Command;

// =========================================================
// Word Lists
// =========================================================

const ADJECTIVES: &[&str] = &[
    "able", "above", "absolute", "accepted", "accurate", "ace", "active", "actual", "adapted",
    "adequate", "advanced", "alert", "alive", "amazing", "ample", "amused", "apparent", "apt",
    "artistic", "assured", "awaited", "awake", "aware", "balanced", "becoming", "beloved",
    "better", "big", "blessed", "bold", "boss", "brave", "brief", "bright", "busy", "calm",
    "capable", "capital", "careful", "caring", "casual", "central", "certain", "champion",
    "charmed", "charming", "cheerful", "chief", "choice", "civil", "classic", "clean", "clear",
    "clever", "climbing", "close", "coherent", "comic", "communal", "complete", "composed",
    "concise", "concrete", "content", "cool", "correct", "cosmic", "crack", "creative", "credible",
    "crisp", "crucial", "cuddly", "cunning", "curious", "current", "cute", "daring", "darling",
    "dashing", "dear", "decent", "deep", "definite", "delicate", "desired", "destined", "devoted",
    "direct", "discrete", "distinct", "diverse", "divine", "dominant", "driven", "dynamic",
    "eager", "easy", "electric", "elegant", "emerging", "eminent", "enabled", "endless", "engaged",
    "enhanced", "enormous", "enough", "epic", "equal", "equipped", "eternal", "ethical", "evident",
    "evolved", "exact", "excited", "exciting", "exotic", "expert", "factual", "fair", "faithful",
    "famous", "fancy", "fast", "feasible", "fine", "finer", "firm", "first", "fit", "fitting",
    "fleet", "flexible", "flowing", "fluent", "flying", "fond", "frank", "free", "fresh", "full",
    "fun", "funky", "funny", "generous", "gentle", "genuine", "giving", "glad", "glorious",
    "glowing", "golden", "good", "gorgeous", "grand", "grateful", "great", "growing", "grown",
    "guided", "handy", "happy", "hardy", "harmless", "healthy", "helpful", "heroic", "hip", "holy",
    "honest", "hopeful", "hot", "huge", "humane", "humble", "humorous", "ideal", "immense",
    "immortal", "immune", "improved", "infinite", "informed", "innocent", "inspired", "integral",
    "intense", "intent", "intimate", "inviting", "joint", "just", "keen", "key", "kind", "knowing",
    "known", "large", "lasting", "leading", "learning", "legal", "lenient", "liberal", "light",
    "liked", "live", "living", "logical", "loved", "loving", "loyal", "lucky", "magical",
    "magnetic", "main", "major", "many", "massive", "master", "mature", "maximum", "measured",
    "merry", "mighty", "mint", "model", "modern", "modest", "moral", "more", "moved", "moving",
    "musical", "mutual", "national", "native", "natural", "nearby", "neat", "needed", "neutral",
    "new", "next", "nice", "noble", "normal", "notable", "noted", "novel", "obliging", "one",
    "open", "optimal", "organic", "patient", "peaceful", "perfect", "pet", "picked", "pleasant",
    "pleased", "pleasing", "poetic", "polished", "polite", "popular", "positive", "possible",
    "powerful", "precious", "precise", "premium", "prepared", "present", "pretty", "primary",
    "prime", "pro", "probable", "profound", "promoted", "prompt", "proper", "proud", "proven",
    "pumped", "pure", "quality", "quick", "quiet", "rapid", "rare", "rational", "ready", "real",
    "refined", "regular", "related", "relative", "relaxed", "relevant", "relieved", "renewed",
    "resolved", "rested", "rich", "right", "robust", "romantic", "ruling", "sacred", "safe",
    "saved", "saving", "secure", "select", "sensible", "set", "settled", "sharing", "sharp",
    "shining", "simple", "sincere", "singular", "skilled", "smart", "smashing", "smiling",
    "smooth", "social", "solid", "sought", "sound", "special", "splendid", "square", "stable",
    "star", "steady", "sterling", "still", "stirred", "striking", "strong", "stunning", "subtle",
    "suitable", "suited", "summary", "sunny", "super", "superb", "supreme", "sure", "sweeping",
    "sweet", "talented", "tender", "thankful", "thorough", "tidy", "tight", "together", "tolerant",
    "top", "topical", "tops", "touched", "touching", "tough", "true", "trusted", "trusting",
    "trusty", "ultimate", "unbiased", "uncommon", "unified", "unique", "united", "upright",
    "upward", "usable", "useful", "valid", "valued", "vast", "verified", "viable", "vital",
    "vocal", "wanted", "warm", "wealthy", "welcome", "well", "whole", "willing", "winning",
    "wired", "wise", "witty", "wondrous", "workable", "working", "worthy",
];

const NAMES: &[&str] = &[
    "ox", "ant", "ape", "asp", "bat", "bee", "boa", "bug", "cat", "cod", "cow", "cub", "doe",
    "dog", "eel", "eft", "elf", "elk", "emu", "ewe", "fly", "fox", "gar", "gnu", "hen", "hog",
    "imp", "jay", "kid", "kit", "koi", "lab", "man", "owl", "pig", "pug", "pup", "ram", "rat",
    "ray", "yak", "bass", "bear", "bird", "boar", "buck", "bull", "calf", "chow", "clam", "colt",
    "crab", "crow", "dane", "deer", "dodo", "dory", "dove", "drum", "duck", "fawn", "fish", "flea",
    "foal", "fowl", "frog", "gnat", "goat", "grub", "gull", "hare", "hawk", "ibex", "joey", "kite",
    "kiwi", "lamb", "lark", "lion", "loon", "lynx", "mako", "mink", "mite", "mole", "moth", "mule",
    "mutt", "newt", "orca", "oryx", "pika", "pony", "puma", "seal", "shad", "slug", "sole", "stag",
    "stud", "swan", "tahr", "teal", "tick", "toad", "tuna", "wasp", "wolf", "worm", "wren", "yeti",
    "adder", "akita", "alien", "aphid", "bison", "boxer", "bream", "bunny", "burro", "camel",
    "chimp", "civet", "cobra", "coral", "corgi", "crane", "dingo", "drake", "eagle", "egret",
    "filly", "finch", "gator", "gecko", "ghost", "ghoul", "goose", "guppy", "heron", "hippo",
    "horse", "hound", "husky", "hyena", "koala", "krill", "leech", "lemur", "liger", "llama",
    "louse", "macaw", "midge", "molly", "moose", "moray", "mouse", "panda", "perch", "prawn",
    "quail", "racer", "raven", "rhino", "robin", "satyr", "shark", "sheep", "shrew", "skink",
    "skunk", "sloth", "snail", "snake", "snipe", "squid", "stork", "swift", "swine", "tapir",
    "tetra", "tiger", "troll", "trout", "viper", "wahoo", "whale", "zebra", "alpaca", "amoeba",
    "baboon", "badger", "beagle", "bedbug", "beetle", "bengal", "bobcat", "caiman", "cattle",
    "cicada", "collie", "condor", "cougar", "coyote", "dassie", "donkey", "dragon", "earwig",
    "falcon", "feline", "ferret", "gannet", "gibbon", "glider", "goblin", "gopher", "grouse",
    "guinea", "hermit", "hornet", "iguana", "impala", "insect", "jackal", "jaguar", "jennet",
    "kitten", "kodiak", "lizard", "locust", "maggot", "magpie", "mammal", "mantis", "marlin",
    "marmot", "marten", "martin", "mayfly", "minnow", "monkey", "mullet", "muskox", "ocelot",
    "oriole", "osprey", "oyster", "parrot", "pigeon", "piglet", "poodle", "possum", "python",
    "quagga", "rabbit", "raptor", "rodent", "roughy", "salmon", "sawfly", "serval", "shiner",
    "shrimp", "spider", "sponge", "tarpon", "thrush", "tomcat", "toucan", "turkey", "turtle",
    "urchin", "vervet", "walrus", "weasel", "weevil", "wombat", "anchovy", "anemone", "bluejay",
    "buffalo", "bulldog", "buzzard", "caribou", "catfish", "chamois", "cheetah", "chicken",
    "chigger", "cowbird", "crappie", "crawdad", "cricket", "dogfish", "dolphin", "firefly",
    "garfish", "gazelle", "gelding", "giraffe", "gobbler", "gorilla", "goshawk", "grackle",
    "griffon", "grizzly", "grouper", "haddock", "hagfish", "halibut", "hamster", "herring",
    "jackass", "javelin", "jawfish", "jaybird", "katydid", "ladybug", "lamprey", "lemming",
    "leopard", "lioness", "lobster", "macaque", "mallard", "mammoth", "manatee", "mastiff",
    "meerkat", "mollusk", "monarch", "mongrel", "monitor", "monster", "mudfish", "muskrat",
    "mustang", "narwhal", "oarfish", "octopus", "opossum", "ostrich", "panther", "peacock",
    "pegasus", "pelican", "penguin", "phoenix", "piranha", "polecat", "primate", "quetzal",
    "raccoon", "rattler", "redbird", "redfish", "reptile", "rooster", "sawfish", "sculpin",
    "seagull", "skylark", "snapper", "spaniel", "sparrow", "sunbeam", "sunbird", "sunfish",
    "tadpole", "termite", "terrier", "unicorn", "vulture", "wallaby", "walleye", "warthog",
    "whippet", "wildcat", "aardvark", "airedale", "albacore", "anteater", "antelope", "arachnid",
    "barnacle", "basilisk", "blowfish", "bluebird", "bluegill", "bonefish", "bullfrog", "cardinal",
    "chipmunk", "cockatoo", "crayfish", "dinosaur", "doberman", "duckling", "elephant", "escargot",
    "flamingo", "flounder", "foxhound", "glowworm", "goldfish", "grubworm", "hedgehog", "honeybee",
    "hookworm", "humpback", "kangaroo", "killdeer", "kingfish", "labrador", "lacewing", "ladybird",
    "lionfish", "longhorn", "mackerel", "malamute", "marmoset", "mastodon", "moccasin", "mongoose",
    "monkfish", "mosquito", "pangolin", "parakeet", "pheasant", "pipefish", "platypus", "polliwog",
    "porpoise", "reindeer", "ringtail", "sailfish", "scorpion", "seahorse", "seasnail", "sheepdog",
    "shepherd", "silkworm", "squirrel", "stallion", "starfish", "starling", "stingray", "stinkbug",
    "sturgeon", "terrapin", "titmouse", "tortoise", "treefrog", "werewolf", "woodcock",
];

// =========================================================
// Petname Generation
//
// Generates deterministic names by iterating through all
// adjective-animal combinations. Wraps around if count
// exceeds the total combinations.
// =========================================================

pub fn generate_petnames(count: usize) -> Vec<String> {
    let mut names = Vec::with_capacity(count);
    let total_combinations = ADJECTIVES.len() * NAMES.len();

    for i in 0..count {
        let idx = i % total_combinations;
        let adj_idx = idx / NAMES.len();
        let name_idx = idx % NAMES.len();
        names.push(format!("{}-{}", ADJECTIVES[adj_idx], NAMES[name_idx]));
    }

    names
}

// =========================================================
// Fuzzy Search
//
// Ranks the petnames with `ui::Matcher`, the matcher and
// configuration of the host's catalog. Returns the best 20 as
// scored entries with highlight positions.
// =========================================================

/// The most rows a search answers with.
const MAX_RESULTS: usize = 20;

pub fn fuzzy_search(query: &str, names: &[String]) -> Vec<Scored<Command>> {
    // The names are scored as they are borrowed, so the 50 000 a
    // keystroke matches against cost no row each; only the best 20
    // become whole rows with their icon, actions and highlights.
    let matcher = ui::Matcher::new(query);
    let mut hits = matcher.rank(names, |name| matcher.score(&[name]));
    hits.truncate(MAX_RESULTS);
    hits.into_iter()
        .map(|hit| {
            let name = names[hit.index].as_str();
            let title = ui::Line::sanitized(name);
            // Copying is the main action, so it runs on Enter as
            // well as on Cmd+C.
            ui::item(name, title.clone())
                .subtitle("Petname (WASM fuzzy search)")
                .icon(Icon::Emoji("🐾".into()))
                .title_highlights(matcher.highlights(title.as_str()))
                .primary("Copy", Command::CopyName(name.to_owned()))
                .copy(Command::CopyName(name.to_owned()))
                .scored(hit.score)
        })
        .collect()
}
