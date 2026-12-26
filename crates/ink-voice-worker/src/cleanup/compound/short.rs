//! Tells a short identifier ("GPT4", "k8s", "utf8") from a short English word or a quantity.

/// Common words of up to four letters. Sorted for binary search.
const STOPWORDS: &[&str] = &[
    "a", "act", "add", "age", "ago", "aid", "aim", "air", "all", "also", "am", "an", "and", "any",
    "are", "area", "arm", "army", "art", "as", "ask", "at", "away", "baby", "back", "bad", "bag",
    "ball", "band", "bank", "bar", "base", "bath", "be", "bear", "beat", "bed", "been", "bell",
    "belt", "best", "bet", "bid", "big", "bill", "bird", "bit", "blow", "blue", "boat", "body",
    "bond", "bone", "book", "born", "boss", "both", "bowl", "box", "boy", "bug", "burn", "bus",
    "busy", "but", "buy", "by", "cab", "call", "calm", "came", "camp", "can", "cap", "car", "card",
    "care", "case", "cash", "cast", "cat", "cell", "chat", "chip", "city", "club", "coal", "coat",
    "code", "cold", "come", "cook", "cool", "cope", "copy", "core", "cost", "cow", "crew", "crop",
    "cry", "cup", "cut", "dad", "dark", "data", "date", "dawn", "day", "days", "dead", "deal",
    "dear", "debt", "deep", "deny", "desk", "dial", "did", "die", "diet", "dig", "dim", "dip",
    "dirt", "disc", "disk", "do", "does", "dog", "done", "door", "dose", "dot", "down", "draw",
    "drew", "drop", "dry", "dual", "due", "dust", "duty", "each", "ear", "earn", "ease", "east",
    "easy", "eat", "edge", "edit", "egg", "else", "end", "era", "even", "ever", "exit", "eye",
    "face", "fact", "fail", "fair", "fall", "fan", "far", "farm", "fast", "fat", "fate", "fear",
    "fed", "fee", "feed", "feel", "feet", "fell", "felt", "few", "file", "fill", "film", "find",
    "fine", "fire", "firm", "fish", "fit", "five", "fix", "flat", "flew", "flow", "fly", "fog",
    "folk", "food", "foot", "for", "form", "fort", "four", "fox", "free", "from", "fuel", "full",
    "fun", "fund", "fur", "gain", "game", "gap", "gas", "gate", "gave", "gear", "gene", "get",
    "gift", "girl", "give", "glad", "go", "goal", "goes", "gold", "gone", "good", "got", "gray",
    "grew", "grey", "grow", "gulf", "gum", "gun", "guy", "gym", "had", "hair", "half", "hall",
    "ham", "hand", "hang", "hard", "harm", "has", "hat", "hate", "have", "he", "head", "hear",
    "heat", "held", "help", "hen", "her", "here", "hero", "hey", "hi", "high", "hill", "him",
    "hip", "hire", "his", "hit", "hold", "hole", "home", "hop", "hope", "host", "hot", "hour",
    "how", "hug", "huge", "hung", "hunt", "hurt", "hut", "i", "iam", "ice", "idea", "if", "ill",
    "in", "inch", "info", "ink", "inn", "into", "iron", "is", "it", "item", "its", "jam", "jar",
    "jaw", "jet", "job", "join", "joy", "jug", "jump", "jury", "just", "keen", "keep", "kept",
    "key", "kick", "kid", "kind", "king", "knee", "knew", "know", "lack", "lady", "laid", "lake",
    "land", "lane", "last", "late", "law", "lay", "lead", "left", "leg", "less", "let", "lie",
    "life", "lift", "like", "line", "link", "lip", "list", "live", "load", "loan", "lock", "log",
    "long", "look", "lose", "loss", "lost", "lot", "love", "low", "luck", "mad", "made", "mail",
    "main", "make", "male", "man", "many", "map", "mass", "may", "me", "meal", "mean", "meat",
    "meet", "men", "menu", "mere", "mile", "milk", "mill", "mind", "mine", "miss", "mix", "mode",
    "mom", "mood", "moon", "more", "most", "move", "much", "mud", "must", "my", "name", "navy",
    "near", "neck", "need", "net", "new", "news", "next", "nice", "nine", "no", "none", "noon",
    "nor", "nose", "not", "note", "now", "of", "off", "oil", "ok", "okay", "old", "on", "once",
    "one", "only", "onto", "open", "or", "oral", "our", "out", "over", "own", "pace", "pack",
    "pad", "page", "paid", "pain", "pair", "palm", "pan", "park", "part", "pass", "past", "path",
    "pay", "peak", "pen", "per", "pet", "pick", "pie", "pig", "pin", "pink", "pipe", "pit", "plan",
    "play", "plot", "plug", "plus", "poem", "poet", "poll", "pool", "poor", "pop", "port", "post",
    "pot", "pull", "pure", "push", "put", "quit", "race", "rail", "rain", "rank", "rare", "rate",
    "raw", "read", "real", "rear", "red", "rely", "rent", "rest", "rice", "rich", "rid", "ride",
    "ring", "rise", "risk", "road", "rock", "rod", "role", "roll", "roof", "room", "root", "rope",
    "rose", "row", "rub", "rule", "run", "rush", "sad", "safe", "said", "sake", "sale", "salt",
    "same", "sand", "save", "say", "sea", "seat", "see", "seed", "seek", "seem", "seen", "self",
    "sell", "send", "sent", "set", "she", "ship", "shop", "shot", "show", "shut", "sick", "side",
    "sign", "sir", "sit", "site", "six", "size", "skin", "sky", "slip", "slow", "snow", "so",
    "soft", "soil", "sold", "sole", "some", "son", "song", "soon", "sort", "soul", "spot", "star",
    "stay", "step", "stop", "such", "suit", "sum", "sun", "sure", "sync", "tab", "tabs", "tail",
    "take", "tale", "talk", "tall", "tank", "tap", "tape", "task", "tax", "tea", "team", "tell",
    "ten", "tend", "term", "test", "text", "than", "that", "the", "them", "then", "they", "thin",
    "this", "thus", "tide", "tie", "tier", "till", "time", "tiny", "tip", "to", "toe", "told",
    "toll", "ton", "tone", "too", "took", "tool", "top", "tour", "town", "toy", "tree", "trip",
    "true", "try", "tune", "turn", "twin", "two", "type", "unit", "up", "upon", "us", "use",
    "used", "user", "uses", "van", "vary", "vast", "very", "via", "view", "vote", "wage", "wait",
    "wake", "walk", "wall", "want", "war", "ward", "warm", "warn", "was", "wash", "wave", "way",
    "ways", "we", "weak", "wear", "week", "well", "went", "were", "west", "wet", "what", "when",
    "who", "whom", "why", "wide", "wife", "wild", "will", "win", "wind", "wine", "wing", "wire",
    "wise", "wish", "with", "won", "wood", "word", "wore", "work", "worn", "wrap", "yard", "yeah",
    "year", "yes", "yet", "you", "your", "zero", "zip", "zone",
];

/// The ASCII letters and digits of `text`, lowercased, and every other script's characters.
fn letters(text: &str) -> String {
    text.chars()
        .filter(|ch| ch.is_ascii_alphanumeric() || !ch.is_ascii())
        .map(|ch| ch.to_ascii_lowercase())
        .collect()
}

pub fn is_stopword(word: &str) -> bool {
    let word = word.trim();
    let letters = letters(word);
    letters.chars().count() <= 1
        || STOPWORDS.binary_search(&letters.as_str()).is_ok()
        || STOPWORDS
            .binary_search(&word.to_ascii_lowercase().as_str())
            .is_ok()
}

/// Whether a term of three or four characters mixes letters and digits the way a name does.
pub fn is_identifier(term: &str) -> bool {
    let letters = letters(term);
    let alphabetic = term.chars().filter(|ch| ch.is_alphabetic()).count();
    if !(3..=4).contains(&letters.chars().count())
        || alphabetic == 0
        || !term.contains(|ch: char| ch.is_ascii_digit())
        || is_stopword(term)
    {
        return false;
    }
    let upper = term.chars().any(char::is_uppercase);
    let lower = term.chars().any(char::is_lowercase);
    let inner_upper = term.chars().skip(1).any(char::is_uppercase);
    inner_upper && lower
        || upper && !lower && alphabetic >= 3
        || !letters.chars().all(|ch| ch.is_ascii_hexdigit()) && !is_quantity(&letters)
}

/// "21st", "5pm", "10ms", "4gb".
fn is_quantity(letters: &str) -> bool {
    const SUFFIXES: [&str; 33] = [
        "st", "nd", "rd", "th", "am", "pm", "ms", "hz", "db", "px", "kb", "mb", "gb", "tb", "cm",
        "mm", "km", "kg", "mg", "ml", "ns", "us", "ps", "s", "x", "p", "m", "g", "h", "w", "v",
        "k", "b",
    ];
    SUFFIXES.iter().any(|suffix| {
        letters
            .strip_suffix(suffix)
            .is_some_and(|count| !count.is_empty() && count.chars().all(|ch| ch.is_ascii_digit()))
    })
}
