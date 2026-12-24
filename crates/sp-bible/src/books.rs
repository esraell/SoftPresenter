//! The sixty-six books: their codes in Bible files, and the names people type for them.

/// One book of the Bible.
pub struct Book {
    /// The code used in Bible files, such as `JOH`.
    pub code: &'static str,
    pub english: &'static str,
    /// Other things people type for it in English, without spaces or full stops, lower case.
    pub english_short: &'static [&'static str],
    pub russian: &'static str,
    pub russian_short: &'static [&'static str],
    /// The Ukrainian name, short as it is written in a reference, and the usual abbreviations
    /// (from the list of the books of the Bible on Ukrainian Wikipedia, in the Ohienko
    /// tradition).
    pub ukrainian: &'static str,
    pub ukrainian_short: &'static [&'static str],
    /// The German name, as the Luther Bible names the book in a reference ("1. Mose",
    /// "Johannes"), and the usual abbreviations (the Loccum guidelines' and the Luther Bible's:
    /// `1mo`, `joh`, `offb`), with an umlaut also written out (`röm`, `roem`); then the
    /// Einheitsübersetzung's names where they differ (`levitikus`, `hohelied`).
    pub german: &'static str,
    pub german_short: &'static [&'static str],
    /// The Spanish name, as the Reina-Valera names the book ("Juan", "1 Corintios",
    /// "Cantares"), and its usual abbreviations (`jn`, `1co`, `gál`), an accent also typed
    /// without (`gal`). Not those that start another language's name of the same book (`ec`,
    /// `1s`, `1p`): an exact Spanish form says the reference is Spanish, which would change the
    /// Bible and verse numbers English typing gets. With Spanish preferred, they still find
    /// their books as names' starts. Not yet checked by a Spanish speaker.
    pub spanish: &'static str,
    pub spanish_short: &'static [&'static str],
}

macro_rules! book {
    (
        $code:literal,
        $en:literal,
        [$($ens:literal),*],
        $ru:literal,
        [$($rus:literal),*],
        $uk:literal,
        [$($uks:literal),*],
        $de:literal,
        [$($des:literal),*],
        $es:literal,
        [$($ess:literal),*]
    ) => {
        Book {
            code: $code,
            english: $en,
            english_short: &[$($ens),*],
            russian: $ru,
            russian_short: &[$($rus),*],
            ukrainian: $uk,
            ukrainian_short: &[$($uks),*],
            german: $de,
            german_short: &[$($des),*],
            spanish: $es,
            spanish_short: &[$($ess),*],
        }
    };
}

/// Every book, in the usual order.
pub const BOOKS: [Book; 66] = [
    book!(
        "GEN",
        "Genesis",
        ["gen", "gn"],
        "Бытие",
        ["быт"],
        "Буття",
        ["1м", "бут"],
        "1. Mose",
        ["1mo", "1mose", "gen", "genesis"],
        "Génesis",
        ["gn", "gén"]
    ),
    book!(
        "EXO",
        "Exodus",
        ["exo", "ex", "exod"],
        "Исход",
        ["исх"],
        "Вихід",
        ["2м", "вих"],
        "2. Mose",
        ["2mo", "2mose", "ex", "exodus"],
        "Éxodo",
        ["éx"]
    ),
    book!(
        "LEV",
        "Leviticus",
        ["lev", "lv"],
        "Левит",
        ["лев"],
        "Левит",
        ["3м", "лев"],
        "3. Mose",
        ["3mo", "3mose", "lev", "levitikus"],
        "Levítico",
        ["lv", "lev"]
    ),
    book!(
        "NUM",
        "Numbers",
        ["num", "nm"],
        "Числа",
        ["чис"],
        "Числа",
        ["4м", "чис"],
        "4. Mose",
        ["4mo", "4mose", "num", "numeri"],
        "Números",
        ["nm", "núm"]
    ),
    book!(
        "DEU",
        "Deuteronomy",
        ["deu", "deut", "dt"],
        "Второзаконие",
        ["втор"],
        "Повторення Закону",
        ["5м", "повт"],
        "5. Mose",
        ["5mo", "5mose", "dtn", "deuteronomium"],
        "Deuteronomio",
        ["dt", "deut"]
    ),
    book!(
        "JOS",
        "Joshua",
        ["jos", "josh"],
        "Иисус Навин",
        ["нав", "навин"],
        "Ісуса Навина",
        ["єг", "нав"],
        "Josua",
        ["jos"],
        "Josué",
        ["jos"]
    ),
    book!(
        "JDG",
        "Judges",
        ["jdg", "judg"],
        "Судьи",
        ["суд"],
        "Суддів",
        ["суд"],
        "Richter",
        ["ri"],
        "Jueces",
        ["jue", "jc"]
    ),
    book!("RUT", "Ruth", ["rut", "ru"], "Руфь", ["руф"], "Рут", ["рут"], "Rut", ["rut", "ruth"], "Rut", ["rt"]),
    book!(
        "1SA",
        "1 Samuel",
        ["1sa", "1sam", "1sm"],
        "1 Царств",
        ["1цар"],
        "1 Самуїлова",
        ["1сам"],
        "1. Samuel",
        ["1sam"],
        "1 Samuel",
        ["1sam"]
    ),
    book!(
        "2SA",
        "2 Samuel",
        ["2sa", "2sam", "2sm"],
        "2 Царств",
        ["2цар"],
        "2 Самуїлова",
        ["2сам"],
        "2. Samuel",
        ["2sam"],
        "2 Samuel",
        ["2sam"]
    ),
    book!(
        "1KI",
        "1 Kings",
        ["1ki", "1kgs", "1kin"],
        "3 Царств",
        ["3цар"],
        "1 Царів",
        ["1цар"],
        "1. Könige",
        ["1kön", "1kon"],
        "1 Reyes",
        ["1re", "1r", "1rey"]
    ),
    book!(
        "2KI",
        "2 Kings",
        ["2ki", "2kgs", "2kin"],
        "4 Царств",
        ["4цар"],
        "2 Царів",
        ["2цар"],
        "2. Könige",
        ["2kön", "2kon"],
        "2 Reyes",
        ["2re", "2r", "2rey"]
    ),
    book!(
        "1CH",
        "1 Chronicles",
        ["1ch", "1chr", "1chron"],
        "1 Паралипоменон",
        ["1пар"],
        "1 Хронік",
        ["1хр"],
        "1. Chronik",
        ["1chr"],
        "1 Crónicas",
        ["1cr", "1cró"]
    ),
    book!(
        "2CH",
        "2 Chronicles",
        ["2ch", "2chr", "2chron"],
        "2 Паралипоменон",
        ["2пар"],
        "2 Хронік",
        ["2хр"],
        "2. Chronik",
        ["2chr"],
        "2 Crónicas",
        ["2cr", "2cró"]
    ),
    book!("EZR", "Ezra", ["ezr"], "Ездра", ["езд"], "Ездри", ["езд"], "Esra", ["esr"], "Esdras", ["esd"]),
    book!("NEH", "Nehemiah", ["neh"], "Неемия", ["неем"], "Неемії", ["неем"], "Nehemia", ["neh"], "Nehemías", ["neh"]),
    book!(
        "EST",
        "Esther",
        ["est", "esth"],
        "Есфирь",
        ["есф"],
        "Естер",
        ["ест"],
        "Ester",
        ["est", "esther"],
        "Ester",
        ["est"]
    ),
    book!("JOB", "Job", ["jb"], "Иов", [], "Йова", ["йов"], "Hiob", ["hi", "ijob"], "Job", ["jb"]),
    book!(
        "PSA",
        "Psalms",
        ["psa", "ps", "psalm", "pss"],
        "Псалтирь",
        ["пс", "псалом", "псалмы", "псалтырь"],
        "Псалом",
        ["пс", "псалми"],
        "Psalmen",
        ["ps", "psalm", "psalter"],
        "Salmos",
        ["sal", "sl", "salmo"]
    ),
    book!(
        "PRO",
        "Proverbs",
        ["pro", "prov", "pr"],
        "Притчи",
        ["прит", "притч"],
        "Приповісті",
        ["пр", "прип"],
        "Sprüche",
        ["spr", "sprichwörter"],
        "Proverbios",
        ["pr", "prov"]
    ),
    book!(
        "ECC",
        "Ecclesiastes",
        ["ecc", "eccl", "eccles"],
        "Екклесиаст",
        ["еккл", "екк"],
        "Екклезіяст",
        ["екл"],
        "Prediger",
        ["pred", "koh", "kohelet"],
        "Eclesiastés",
        ["ecl"]
    ),
    book!(
        "SOL",
        "Song of Solomon",
        ["sol", "song", "songofsongs", "sos", "sng"],
        "Песня Песней",
        ["песн", "песнь"],
        "Пісня над піснями",
        ["пісн"],
        "Hoheslied",
        ["hld", "hohelied"],
        "Cantares",
        ["cnt", "cant", "cantardeloscantares"]
    ),
    book!("ISA", "Isaiah", ["isa", "is"], "Исаия", ["ис"], "Ісаї", ["іс"], "Jesaja", ["jes"], "Isaías", ["is"]),
    book!("JER", "Jeremiah", ["jer"], "Иеремия", ["иер"], "Єремії", ["єр"], "Jeremia", ["jer"], "Jeremías", ["jer"]),
    book!(
        "LAM",
        "Lamentations",
        ["lam"],
        "Плач Иеремии",
        ["плач"],
        "Плач Єремії",
        ["плач"],
        "Klagelieder",
        ["klgl", "klag"],
        "Lamentaciones",
        ["lm", "lam"]
    ),
    book!(
        "EZE",
        "Ezekiel",
        ["eze", "ezek", "ezk"],
        "Иезекииль",
        ["иез"],
        "Єзекіїля",
        ["єз"],
        "Hesekiel",
        ["hes", "ezechiel"],
        "Ezequiel",
        ["eze"]
    ),
    book!(
        "DAN",
        "Daniel",
        ["dan", "dn"],
        "Даниил",
        ["дан"],
        "Даниїла",
        ["дан"],
        "Daniel",
        ["dan"],
        "Daniel",
        ["dn", "dan"]
    ),
    book!("HOS", "Hosea", ["hos"], "Осия", ["ос"], "Осії", ["ос"], "Hosea", ["hos"], "Oseas", ["os"]),
    book!("JOE", "Joel", ["joe", "jl"], "Иоиль", ["иоил"], "Йоіла", ["йоіл"], "Joel", ["joel"], "Joel", ["jl"]),
    book!("AMO", "Amos", ["amo", "am"], "Амос", ["ам"], "Амоса", ["ам"], "Amos", ["am"], "Amós", ["am"]),
    book!(
        "OBA",
        "Obadiah",
        ["oba", "obad", "ob"],
        "Авдий",
        ["авд"],
        "Овдія",
        ["овд"],
        "Obadja",
        ["ob", "obd"],
        "Abdías",
        ["abd"]
    ),
    book!("JON", "Jonah", ["jon", "jnh"], "Иона", ["ион"], "Йони", ["йона"], "Jona", ["jon"], "Jonás", ["jon"]),
    book!("MIC", "Micah", ["mic"], "Михей", ["мих"], "Михея", ["мих"], "Micha", ["mi"], "Miqueas", ["mi", "miq"]),
    book!("NAH", "Nahum", ["nah", "na"], "Наум", [], "Наума", ["наум"], "Nahum", ["nah"], "Nahúm", ["nah"]),
    book!("HAB", "Habakkuk", ["hab"], "Аввакум", ["авв"], "Авакума", ["ав"], "Habakuk", ["hab"], "Habacuc", ["hab"]),
    book!(
        "ZEP",
        "Zephaniah",
        ["zep", "zeph"],
        "Софония",
        ["соф"],
        "Софонії",
        ["соф"],
        "Zefanja",
        ["zef", "zeph", "zephanja"],
        "Sofonías",
        ["sof"]
    ),
    book!("HAG", "Haggai", ["hag"], "Аггей", ["агг"], "Огія", ["ог"], "Haggai", ["hag"], "Hageo", ["hag"]),
    book!(
        "ZEC",
        "Zechariah",
        ["zec", "zech"],
        "Захария",
        ["зах"],
        "Захарія",
        ["зах"],
        "Sacharja",
        ["sach"],
        "Zacarías",
        ["zac"]
    ),
    book!("MAL", "Malachi", ["mal"], "Малахия", ["мал"], "Малахії", ["мал"], "Maleachi", ["mal"], "Malaquías", ["mal"]),
    book!(
        "MAT",
        "Matthew",
        ["mat", "matt", "mt"],
        "От Матфея",
        ["мф", "матфея", "мат"],
        "Від Матвія",
        ["мт", "матвія"],
        "Matthäus",
        ["mt", "matth"],
        "Mateo",
        ["mt", "mat"]
    ),
    book!(
        "MAR",
        "Mark",
        ["mar", "mk", "mrk"],
        "От Марка",
        ["мк", "марка", "мар"],
        "Від Марка",
        ["мр", "мк", "марка"],
        "Markus",
        ["mk", "mark"],
        "Marcos",
        ["mr", "mc"]
    ),
    book!(
        "LUK",
        "Luke",
        ["luk", "lk"],
        "От Луки",
        ["лк", "луки", "лук"],
        "Від Луки",
        ["лк", "луки"],
        "Lukas",
        ["lk", "luk"],
        "Lucas",
        ["lc", "luc"]
    ),
    book!(
        "JOH",
        "John",
        ["joh", "jn", "jhn"],
        "От Иоанна",
        ["ин", "иоанна", "иоан"],
        "Від Івана",
        ["ів", "івана"],
        "Johannes",
        ["joh"],
        "Juan",
        ["jn"]
    ),
    book!(
        "ACT",
        "Acts",
        ["act", "ac"],
        "Деяния",
        ["деян"],
        "Дії",
        ["дії"],
        "Apostelgeschichte",
        ["apg"],
        "Hechos",
        ["hch", "hech"]
    ),
    book!(
        "ROM",
        "Romans",
        ["rom", "ro", "rm"],
        "К Римлянам",
        ["рим", "римлянам"],
        "До римлян",
        ["рим"],
        "Römer",
        ["röm"],
        "Romanos",
        ["ro", "rom"]
    ),
    book!(
        "1CO",
        "1 Corinthians",
        ["1co", "1cor"],
        "1 Коринфянам",
        ["1кор"],
        "1 до коринтян",
        ["1кор"],
        "1. Korinther",
        ["1kor"],
        "1 Corintios",
        ["1co", "1cor"]
    ),
    book!(
        "2CO",
        "2 Corinthians",
        ["2co", "2cor"],
        "2 Коринфянам",
        ["2кор"],
        "2 до коринтян",
        ["2кор"],
        "2. Korinther",
        ["2kor"],
        "2 Corintios",
        ["2co", "2cor"]
    ),
    book!(
        "GAL",
        "Galatians",
        ["gal"],
        "Галатам",
        ["гал"],
        "До галатів",
        ["гал"],
        "Galater",
        ["gal"],
        "Gálatas",
        ["gál"]
    ),
    book!("EPH", "Ephesians", ["eph"], "Ефесянам", ["еф"], "До ефесян", ["еф"], "Epheser", ["eph"], "Efesios", ["ef"]),
    book!(
        "PHI",
        "Philippians",
        ["phi", "phil", "php"],
        "Филиппийцам",
        ["флп", "фил"],
        "До филип\u{2019}ян",
        ["фил"],
        "Philipper",
        ["phil"],
        "Filipenses",
        ["fil", "flp"]
    ),
    book!(
        "COL",
        "Colossians",
        ["col"],
        "Колоссянам",
        ["кол"],
        "До колосян",
        ["кол"],
        "Kolosser",
        ["kol"],
        "Colosenses",
        ["col"]
    ),
    book!(
        "1TH",
        "1 Thessalonians",
        ["1th", "1thess", "1thes"],
        "1 Фессалоникийцам",
        ["1фес"],
        "1 до солунян",
        ["1сол"],
        "1. Thessalonicher",
        ["1thess", "1thes", "1th"],
        "1 Tesalonicenses",
        ["1ts", "1tes"]
    ),
    book!(
        "2TH",
        "2 Thessalonians",
        ["2th", "2thess", "2thes"],
        "2 Фессалоникийцам",
        ["2фес"],
        "2 до солунян",
        ["2сол"],
        "2. Thessalonicher",
        ["2thess", "2thes", "2th"],
        "2 Tesalonicenses",
        ["2ts", "2tes"]
    ),
    book!(
        "1TI",
        "1 Timothy",
        ["1ti", "1tim"],
        "1 Тимофею",
        ["1тим"],
        "1 до Тимофія",
        ["1тим"],
        "1. Timotheus",
        ["1tim"],
        "1 Timoteo",
        ["1ti", "1tim"]
    ),
    book!(
        "2TI",
        "2 Timothy",
        ["2ti", "2tim"],
        "2 Тимофею",
        ["2тим"],
        "2 до Тимофія",
        ["2тим"],
        "2. Timotheus",
        ["2tim"],
        "2 Timoteo",
        ["2ti", "2tim"]
    ),
    book!("TIT", "Titus", ["tit"], "Титу", ["тит"], "До Тита", ["тит"], "Titus", ["tit"], "Tito", ["tit"]),
    book!(
        "PHM",
        "Philemon",
        ["phm", "philem"],
        "Филимону",
        ["флм"],
        "До Филимона",
        ["филим"],
        "Philemon",
        ["phlm", "philem"],
        "Filemón",
        ["flm"]
    ),
    book!("HEB", "Hebrews", ["heb"], "Евреям", ["евр"], "До євреїв", ["євр"], "Hebräer", ["hebr"], "Hebreos", ["heb"]),
    book!(
        "JAM",
        "James",
        ["jam", "jas"],
        "Иакова",
        ["иак"],
        "Якова",
        ["як"],
        "Jakobus",
        ["jak"],
        "Santiago",
        ["stg", "sant"]
    ),
    book!(
        "1PE",
        "1 Peter",
        ["1pe", "1pet", "1pt"],
        "1 Петра",
        ["1пет", "1петр"],
        "1 Петра",
        ["1петр"],
        "1. Petrus",
        ["1petr", "1pet"],
        "1 Pedro",
        ["1pe", "1ped"]
    ),
    book!(
        "2PE",
        "2 Peter",
        ["2pe", "2pet", "2pt"],
        "2 Петра",
        ["2пет", "2петр"],
        "2 Петра",
        ["2петр"],
        "2. Petrus",
        ["2petr", "2pet"],
        "2 Pedro",
        ["2pe", "2ped"]
    ),
    book!(
        "1JO",
        "1 John",
        ["1jo", "1jn", "1jhn"],
        "1 Иоанна",
        ["1ин", "1иоан"],
        "1 Івана",
        ["1ів"],
        "1. Johannes",
        ["1joh"],
        "1 Juan",
        ["1jn"]
    ),
    book!(
        "2JO",
        "2 John",
        ["2jo", "2jn", "2jhn"],
        "2 Иоанна",
        ["2ин", "2иоан"],
        "2 Івана",
        ["2ів"],
        "2. Johannes",
        ["2joh"],
        "2 Juan",
        ["2jn"]
    ),
    book!(
        "3JO",
        "3 John",
        ["3jo", "3jn", "3jhn"],
        "3 Иоанна",
        ["3ин", "3иоан"],
        "3 Івана",
        ["3ів"],
        "3. Johannes",
        ["3joh"],
        "3 Juan",
        ["3jn"]
    ),
    book!("JUD", "Jude", ["jud", "jd"], "Иуды", ["иуд"], "Юди", ["юд"], "Judas", ["jud"], "Judas", ["jud"]),
    book!(
        "REV",
        "Revelation",
        ["rev", "rv", "revelations"],
        "Откровение",
        ["откр", "отк"],
        "Об\u{2019}явлення",
        ["об", "обявлення"],
        "Offenbarung",
        ["offb", "offenb", "off"],
        "Apocalipsis",
        ["apoc"]
    ),
];

/// What was typed, or a name or short form, for matching: no spaces, full stops or apostrophes
/// (typed as ', ’ or ʼ), in lower case, German's ä, ö, ü and ß written out (ae, oe, ue, ss),
/// as a keyboard without them types them: "Roem" is "Röm", "Roemer" "Römer"; and the accented
/// vowels of Spanish (á, é, í, ó, ú) and German's ë read as the plain letter, as they are often
/// typed: "Genesis" is "Génesis", "Galatas" "Gálatas", "Joel" "Joël".
fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars().filter(|c| !c.is_whitespace() && !matches!(c, '.' | '\'' | '\u{2019}' | '\u{2bc}')) {
        for c in c.to_lowercase() {
            match c {
                'ä' => out.push_str("ae"),
                'ö' => out.push_str("oe"),
                'ü' => out.push_str("ue"),
                'ß' => out.push_str("ss"),
                'á' => out.push('a'),
                'é' | 'ë' => out.push('e'),
                'í' => out.push('i'),
                'ó' => out.push('o'),
                'ú' => out.push('u'),
                c => out.push(c),
            }
        }
    }
    out
}

/// Whether what was typed (already plain) is one of a book's short forms.
fn is_short(shorts: &[&str], typed: &str) -> bool {
    shorts.iter().any(|short| plain(short) == typed)
}

/// Whether a book's name starts with what was typed (already plain), also without the word
/// that joins it, at its start or after its number: "Иоанна" finds "От Иоанна", "Івана" finds
/// "Від Івана" and "1 корин" finds "1 до коринтян".
fn name_starts(name: &str, joins: &[&str], typed: &str) -> bool {
    let name = plain(name);
    if name.starts_with(typed) {
        return true;
    }
    let digits: String = name.chars().take_while(char::is_ascii_digit).collect();
    let rest = &name[digits.len()..];
    joins.iter().any(|join| rest.strip_prefix(join).is_some_and(|after| format!("{digits}{after}").starts_with(typed)))
}

/// Whether a book's name in `language` starts with what was typed (already plain).
fn starts_in(book: &Book, language: &str, typed: &str) -> bool {
    match language {
        "ru" => name_starts(book.russian, &["от", "к"], typed),
        "uk" => name_starts(book.ukrainian, &["від", "до"], typed),
        "de" => name_starts(book.german, &[], typed),
        "es" => {
            name_starts(book.spanish, &[], typed)
                || (book.code == "SOL" && name_starts("Cantar de los Cantares", &[], typed))
        }
        _ => name_starts(book.english, &[], typed),
    }
}

/// Books whose names start with what was typed, best first, each with its name in the
/// language it matched in: exact names and short forms first, then names starting with the
/// text. Each pass tries `preferred` first, then the languages in `allowed` in order, skipping
/// duplicates and languages without book names. Within each language the books are in Bible order.
pub fn suggest_books(typed: &str, preferred: &str, allowed: &[&str], limit: usize) -> Vec<(usize, &'static str)> {
    let typed = plain(typed);
    if typed.is_empty() {
        return Vec::new();
    }
    let names = |book: &'static Book, language: &str| -> (&'static str, &'static [&'static str]) {
        match language {
            "ru" => (book.russian, book.russian_short),
            "uk" => (book.ukrainian, book.ukrainian_short),
            "de" => (book.german, book.german_short),
            "es" => (book.spanish, book.spanish_short),
            _ => (book.english, book.english_short),
        }
    };
    let mut order = Vec::new();
    for language in std::iter::once(preferred).chain(allowed.iter().copied()) {
        if LANGUAGES.contains(&language) && !order.contains(&language) {
            order.push(language);
        }
    }
    let mut found: Vec<(usize, &'static str)> = Vec::new();
    let mut add = |book: usize, name: &'static str| {
        if !found.iter().any(|(have, _)| *have == book) {
            found.push((book, name));
        }
    };
    // A short form read only in the language preferred ("He" in Spanish is Hebreos).
    for (only_in, short, code) in PREFERRED_ONLY {
        if only_in == preferred
            && short == typed
            && let Some(at) = book_by_code(code)
        {
            add(at, names(&BOOKS[at], preferred).0);
        }
    }
    // Exact names and short forms first ("jn" is John before anything starting with "jn").
    for other in &order {
        for (at, book) in BOOKS.iter().enumerate() {
            let (name, shorts) = names(book, other);
            if plain(name) == typed || is_short(shorts, &typed) {
                add(at, name);
            }
        }
    }
    for other in order {
        for (at, book) in BOOKS.iter().enumerate() {
            if starts_in(book, other, &typed) {
                add(at, names(book, other).0);
            }
        }
    }
    found.truncate(limit);
    found
}

/// The book someone means by what they typed, as its place in [`BOOKS`]. An exact name or
/// short form wins; otherwise the first book whose name starts with what was typed.
pub fn find_book(typed: &str) -> Option<usize> {
    find_book_in(typed, "")
}

/// The same, reading what was typed in a language first (`en`, `ru`, `uk`, `de` or `es`): the
/// same short form can name different books ("1 Цар" is 1 Samuel in Russian but 1 Kings in
/// Ukrainian).
pub fn find_book_in(typed: &str, language: &str) -> Option<usize> {
    find_book_typed(typed, language).map(|(book, _)| book)
}

/// The languages a book's names are written in, in the order they are tried when none is
/// preferred.
const LANGUAGES: [&str; 5] = ["en", "ru", "uk", "de", "es"];

/// Short forms a language reads as a book only when it is preferred: elsewhere they begin
/// another book's name, which they must go on finding. Spanish Bibles write Hebrews "He", where
/// a German start finds Hesekiel; without it a Spanish start would find Hechos (Acts).
const PREFERRED_ONLY: [(&str, &str, &str); 1] = [("es", "he", "HEB")];

/// [`find_book_in`], also saying which languages what was typed names the book in (`en`, `ru`,
/// `uk`, `de`, `es`, in that order). More than one when a name or short form is the same in two:
/// "Пс", "Лев" and "1 Кор" are Russian and Ukrainian alike, "Joh" English and German, "Dan"
/// English, German and Spanish. An exact name or short form decides the languages when there is
/// one; otherwise every language whose name starts with what was typed. German starts are tried
/// first only when German is preferred, and otherwise after the other three, so a start typed in
/// English finds what it always found ("He" is still Hebrews, not Hesekiel). Spanish starts are
/// tried only when Spanish is preferred: elsewhere words searched for ("can", the start of
/// Cantares) would read as a book.
pub fn find_book_typed(typed: &str, language: &str) -> Option<(usize, Vec<&'static str>)> {
    let typed = plain(typed);
    if typed.is_empty() {
        return None;
    }
    let exact_in = |book: &Book, language: &str| match language {
        "en" => plain(book.english) == typed || is_short(book.english_short, &typed),
        "ru" => plain(book.russian) == typed || is_short(book.russian_short, &typed),
        "uk" => plain(book.ukrainian) == typed || is_short(book.ukrainian_short, &typed),
        "de" => plain(book.german) == typed || is_short(book.german_short, &typed),
        "es" => plain(book.spanish) == typed || is_short(book.spanish_short, &typed),
        _ => false,
    };
    if let Some(&(said_in, _, code)) =
        PREFERRED_ONLY.iter().find(|(only_in, short, _)| *only_in == language && *short == typed)
    {
        return book_by_code(code).map(|found| (found, vec![said_in]));
    }
    let exact_languages = |book: &Book| -> Vec<&'static str> {
        let mut found: Vec<&'static str> = LANGUAGES.into_iter().filter(|language| exact_in(book, language)).collect();
        // A book's code is written in Latin letters, as English is.
        if found.is_empty() && book.code.eq_ignore_ascii_case(&typed) {
            found.push("en");
        }
        found
    };
    if let Some(found) = BOOKS.iter().position(|book| exact_in(book, language)) {
        return Some((found, exact_languages(&BOOKS[found])));
    }
    let exact = BOOKS.iter().position(|book| {
        book.code.eq_ignore_ascii_case(&typed) || LANGUAGES.iter().any(|language| exact_in(book, language))
    });
    if let Some(found) = exact {
        return Some((found, exact_languages(&BOOKS[found])));
    }
    let starts_only_in = |language: &str| BOOKS.iter().position(|book| starts_in(book, language, &typed));
    let found = ["de", "es"]
        .contains(&language)
        .then(|| starts_only_in(language))
        .flatten()
        .or_else(|| {
            BOOKS.iter().position(|book| ["en", "ru", "uk"].iter().any(|language| starts_in(book, language, &typed)))
        })
        .or_else(|| starts_only_in("de"))?;
    Some((found, LANGUAGES.into_iter().filter(|language| starts_in(&BOOKS[found], language, &typed)).collect()))
}

/// A book's name as a language writes it (`ru`, `uk`, `de`, `es`; English for any other).
pub fn book_name(book: usize, language: &str) -> &'static str {
    let names = &BOOKS[book.min(BOOKS.len() - 1)];
    match language {
        "ru" => names.russian,
        "uk" => names.ukrainian,
        "de" => names.german,
        "es" => names.spanish,
        _ => names.english,
    }
}

/// A book's name as people read it in a reference to part of it, in a language (`en`, `ru`,
/// `uk`, `de`, `es`; English for any other): the Psalms named as one psalm when the reference is
/// all in one ("Psalm 23", "Псалом 22", German "Psalm 23", Spanish "Salmo 23"), and as psalms
/// when it runs across several ("Psalms 23–24"; in Ukrainian "Псалми", in German "Psalmen", in
/// Spanish "Salmos"; Russian keeps the book's name, "Псалтирь"); any other book as
/// [`book_name`] has it. Each of these names reads back as the same book. For what people read
/// (a title, the reference on a slide); what is kept and read back again is named by
/// `label_in`, with the books' own names.
pub fn reading_book_name(book: usize, language: &str, one_chapter: bool) -> &'static str {
    if BOOKS[book.min(BOOKS.len() - 1)].code != "PSA" {
        return book_name(book, language);
    }
    match (language, one_chapter) {
        ("ru", true) => "Псалом",
        ("uk", false) => "Псалми",
        ("es", true) => "Salmo",
        ("es", false) => book_name(book, language),
        ("ru" | "uk", _) => book_name(book, language),
        (_, true) => "Psalm",
        _ => book_name(book, language),
    }
}

/// A book's place in [`BOOKS`] from its code in a Bible file.
pub fn book_by_code(code: &str) -> Option<usize> {
    BOOKS.iter().position(|book| book.code == code)
}

/// A book's place in [`BOOKS`] from its standard three-letter code (as USFM, USX and the
/// numbering tables write it, in any case), or from the code our own files use where the two
/// differ.
pub fn book_by_standard_code(code: &str) -> Option<usize> {
    let code = code.trim().to_ascii_uppercase();
    let ours = match code.as_str() {
        "SNG" => "SOL",
        "EZK" => "EZE",
        "JOL" => "JOE",
        "NAM" => "NAH",
        "MRK" => "MAR",
        "JHN" => "JOH",
        "PHP" => "PHI",
        "JAS" => "JAM",
        "1JN" => "1JO",
        "2JN" => "2JO",
        "3JN" => "3JO",
        other => other,
    };
    book_by_code(ours)
}

/// The sixty-six books' names in OSIS files (`Gen`, `Exod`… `Rev`), in the order of [`BOOKS`].
const OSIS_NAMES: [&str; 66] = [
    "Gen", "Exod", "Lev", "Num", "Deut", "Josh", "Judg", "Ruth", "1Sam", "2Sam", "1Kgs", "2Kgs", "1Chr", "2Chr",
    "Ezra", "Neh", "Esth", "Job", "Ps", "Prov", "Eccl", "Song", "Isa", "Jer", "Lam", "Ezek", "Dan", "Hos", "Joel",
    "Amos", "Obad", "Jonah", "Mic", "Nah", "Hab", "Zeph", "Hag", "Zech", "Mal", "Matt", "Mark", "Luke", "John", "Acts",
    "Rom", "1Cor", "2Cor", "Gal", "Eph", "Phil", "Col", "1Thess", "2Thess", "1Tim", "2Tim", "Titus", "Phlm", "Heb",
    "Jas", "1Pet", "2Pet", "1John", "2John", "3John", "Jude", "Rev",
];

/// A book's place in [`BOOKS`] from its name in an OSIS file (`Gen`, `Ps`, `1John`), in any case.
pub fn book_by_osis(name: &str) -> Option<usize> {
    OSIS_NAMES.iter().position(|osis| osis.eq_ignore_ascii_case(name.trim()))
}

/// A book's place in [`BOOKS`] from its number in the usual order, 1 (Genesis) to 66
/// (Revelation). Numbers past 66 are the books some Bibles add, which the app leaves out.
pub fn book_by_number(number: u32) -> Option<usize> {
    (1..=66).contains(&number).then(|| number as usize - 1)
}

/// A book's place in [`BOOKS`] from its name as a Bible file writes it, in English, Russian,
/// Ukrainian, German or Spanish: a name, short form or code exactly; else the most words at its start that are
/// one ("Revelation of John", "Деяния апостолов"). Books some Bibles add ("Judith") find none.
///
/// A file's name for a book is untrusted and may be any length: only its first
/// [`WRITTEN_NAME_CHARS`] characters and [`WRITTEN_NAME_WORDS`] words are looked at, against
/// every book's names made plain once, so it takes the same short time whatever it is.
pub fn book_by_written_name(name: &str) -> Option<usize> {
    let known = written_names();
    let exactly = |typed: &str| known.get(typed).copied();
    let name: String = name.chars().take(WRITTEN_NAME_CHARS).collect();
    let mut words: Vec<String> =
        name.split([' ', '.', '\u{a0}']).map(plain).filter(|w| !w.is_empty()).take(WRITTEN_NAME_WORDS).collect();
    // "II Kings" is 2 Kings.
    let several = words.len() > 1;
    if let Some(first) = words.first_mut()
        && let Some(number) = ["i", "ii", "iii"].iter().position(|roman| first == roman)
        && several
    {
        *first = (number + 1).to_string();
    }
    (1..=words.len()).rev().find_map(|count| exactly(&words[..count].concat()))
}

/// The most characters of a book's name in a Bible file that are looked at. The longest name
/// of a book is under forty.
const WRITTEN_NAME_CHARS: usize = 100;
/// The most words of a book's name in a Bible file that are looked at.
const WRITTEN_NAME_WORDS: usize = 12;

/// Every book's names, short forms and code, made plain, each with the book it names (the
/// first book, in the usual order, where two share one). Made once.
fn written_names() -> &'static std::collections::HashMap<String, usize> {
    static NAMES: std::sync::OnceLock<std::collections::HashMap<String, usize>> = std::sync::OnceLock::new();
    NAMES.get_or_init(|| {
        let mut names = std::collections::HashMap::new();
        for (at, book) in BOOKS.iter().enumerate() {
            let forms = [book.english, book.russian, book.ukrainian, book.german, book.spanish]
                .into_iter()
                .map(plain)
                .chain(
                    book.english_short
                        .iter()
                        .chain(book.russian_short)
                        .chain(book.ukrainian_short)
                        .chain(book.german_short)
                        .chain(book.spanish_short)
                        .map(|short| plain(short)),
                )
                .chain(std::iter::once(book.code.to_lowercase()));
            for form in forms {
                names.entry(form).or_insert(at);
            }
        }
        names
    })
}

#[cfg(test)]
mod tests {

    #[test]
    fn an_apostrophe_typed_any_way_finds_the_book() {
        let revelation = BOOKS.iter().position(|book| book.code == "REV");
        let philippians = BOOKS.iter().position(|book| book.code == "PHI");
        for typed in ["Об'явлення", "Об\u{2019}явлення", "Об\u{2bc}явлення", "Обявлення"]
        {
            assert_eq!(find_book_in(typed, "uk"), revelation, "{typed}");
        }
        assert_eq!(find_book_in("До филип'ян", "uk"), philippians);
        assert_eq!(BOOKS[revelation.unwrap()].ukrainian, "Об\u{2019}явлення", "shown with a typographic apostrophe");
    }

    #[test]
    fn suggestions_rank_exact_forms_then_the_bibles_language_and_name_the_book_as_matched() {
        let allowed = ["en", "ru", "uk", "de"];
        let names = |typed: &str, language: &str| -> Vec<&str> {
            suggest_books(typed, language, &allowed, 6).into_iter().map(|(_, name)| name).collect()
        };
        assert_eq!(names("jo", "en"), ["Joshua", "Job", "Joel", "Jonah", "John"]);
        assert_eq!(names("jn", "en")[0], "John", "a short form comes first");
        assert_eq!(names("Ів", "uk")[0], "Від Івана");
        assert_eq!(names("1 ко", "uk"), ["1 до коринтян"]);
        assert_eq!(names("Ин", "ru")[0], "От Иоанна");
        // A Russian Bible reads "1 Цар" as 1 Samuel; a Ukrainian one as 1 Kings.
        let first = |typed: &str, language: &str| BOOKS[suggest_books(typed, language, &allowed, 1)[0].0].code;
        assert_eq!(first("1 Цар", "ru"), "1SA");
        assert_eq!(first("1 Цар", "uk"), "1KI");
        assert!(suggest_books("", "en", &allowed, 6).is_empty());
        assert!(suggest_books("zzz", "en", &allowed, 6).is_empty());
    }

    #[test]
    fn suggestions_use_only_the_preferred_and_allowed_languages() {
        let russian = ["en", "ru"];
        let german = ["en", "de"];
        assert!(suggest_books("K", "en", &russian, 8).is_empty());
        assert!(suggest_books("К", "en", &russian, 8).iter().any(|&(_, name)| name == "Колоссянам"));
        let names: Vec<_> = suggest_books("K", "en", &german, 8).into_iter().map(|(_, name)| name).collect();
        assert!(names.contains(&"Kolosser"));
        assert!(names.contains(&"Klagelieder"));

        for (typed, name) in
            [("1 Kö", "1. Könige"), ("2 Kö", "2. Könige"), ("Kolosser", "Kolosser"), ("klag", "Klagelieder")]
        {
            assert!(suggest_books(typed, "en", &russian, 8).is_empty(), "{typed}");
            assert_eq!(suggest_books(typed, "en", &german, 1)[0].1, name);
        }
        assert!(suggest_books("Jo", "", &["fr"], 8).is_empty());
        assert_eq!(suggest_books("Колос", "en", &["uk", "ru", "uk"], 8)[0].1, "До колосян");
        assert_eq!(suggest_books("Колос", "ru", &["uk", "ru", "uk"], 8)[0].1, "Колоссянам");
    }

    use super::*;

    #[test]
    fn every_english_and_russian_short_form_still_finds_its_book() {
        for (at, book) in BOOKS.iter().enumerate() {
            for short in book.english_short.iter().chain(book.russian_short) {
                assert_eq!(find_book(short), Some(at), "{short} should find {}", book.english);
            }
            assert_eq!(find_book(book.english), Some(at));
            assert_eq!(find_book(book.russian), Some(at));
        }
    }

    #[test]
    fn ukrainian_names_and_short_forms_find_their_books() {
        let john = BOOKS.iter().position(|b| b.code == "JOH");
        assert_eq!(find_book_in("Ів", "uk"), john);
        assert_eq!(find_book("Від Івана"), john);
        assert_eq!(find_book("Івана"), john, "found without the \"від\" too");
        assert_eq!(find_book_in("Мт", "uk"), BOOKS.iter().position(|b| b.code == "MAT"));
        assert_eq!(find_book_in("1 Кор", "uk"), BOOKS.iter().position(|b| b.code == "1CO"));
        for (at, book) in BOOKS.iter().enumerate() {
            assert_eq!(find_book_in(book.ukrainian, "uk"), Some(at), "{}", book.ukrainian);
            for short in book.ukrainian_short {
                assert_eq!(find_book_in(short, "uk"), Some(at), "{short} should find {}", book.ukrainian);
            }
        }
    }

    #[test]
    fn the_languages_a_book_was_typed_in_are_said() {
        let typed = |text: &str, language: &str| {
            find_book_typed(text, language).map(|(book, languages)| (BOOKS[book].code, languages))
        };
        assert_eq!(typed("gen", ""), Some(("GEN", vec!["en", "de", "es"])), "Gen is German's too, and Spanish Gén");
        assert_eq!(typed("Gn", ""), Some(("GEN", vec!["en", "es"])), "Spanish Bibles write Gn too");
        assert_eq!(typed("Matthew", "ru"), Some(("MAT", vec!["en"])), "a preference never changes the language");
        assert_eq!(
            typed("Genesis", "ru"),
            Some(("GEN", vec!["en", "de", "es"])),
            "the Einheitsübersetzung's name, and Génesis without its accent"
        );
        assert_eq!(typed("Быт", "en"), Some(("GEN", vec!["ru"])));
        assert_eq!(typed("Бут", "ru"), Some(("GEN", vec!["uk"])));
        assert_eq!(typed("Ин", ""), Some(("JOH", vec!["ru"])));
        assert_eq!(typed("Ів", "ru"), Some(("JOH", vec!["uk"])));
        // Spelt alike in Russian and Ukrainian: both.
        assert_eq!(typed("Пс", "ru"), Some(("PSA", vec!["ru", "uk"])));
        assert_eq!(typed("1 Кор", ""), Some(("1CO", vec!["ru", "uk"])));
        assert_eq!(typed("Левит", "uk"), Some(("LEV", vec!["ru", "uk"])));
        // "1 Цар" is a different book in each; the one read is the one said.
        assert_eq!(typed("1 Цар", "ru"), Some(("1SA", vec!["ru"])));
        assert_eq!(typed("1 Цар", "uk"), Some(("1KI", vec!["uk"])));
        // The start of a name, and a book's code.
        assert_eq!(typed("Gene", ""), Some(("GEN", vec!["en", "es"])), "Genesis and Génesis");
        assert_eq!(typed("Matt", ""), Some(("MAT", vec!["en"])));
        assert_eq!(typed("Быти", ""), Some(("GEN", vec!["ru"])));
        assert_eq!(typed("JHN", ""), Some(("JOH", vec!["en"])));
        // Spanish, whole names and short forms, an accent typed or not.
        assert_eq!(typed("Juan", "en"), Some(("JOH", vec!["es"])));
        assert_eq!(typed("1 Corintios", ""), Some(("1CO", vec!["es"])));
        assert_eq!(typed("Galatas", "en"), Some(("GAL", vec!["es"])));
        assert_eq!(typed("Dan", "es"), Some(("DAN", vec!["en", "de", "es"])));
        // "He" is Hebreos when Spanish is preferred, and a start everywhere else.
        assert_eq!(typed("He", "es"), Some(("HEB", vec!["es"])));
        assert_eq!(typed("He", "de"), Some(("EZE", vec!["de"])));
        assert_eq!(typed("3:16", ""), None);
        assert_eq!(typed("", "en"), None);
    }

    #[test]
    fn german_names_and_short_forms_find_their_books() {
        let code = |typed: &str, preferred: &str| find_book_in(typed, preferred).map(|book| BOOKS[book].code);
        for (typed, book) in [
            ("Joh", "JOH"),
            ("Johannes", "JOH"),
            ("1. Mose", "GEN"),
            ("1Mo", "GEN"),
            ("1 Mose", "GEN"),
            ("5. Mose", "DEU"),
            ("Ri", "JDG"),
            ("Hi", "JOB"),
            ("Spr", "PRO"),
            ("Pred", "ECC"),
            ("Hld", "SOL"),
            ("Jes", "ISA"),
            ("Hes", "EZE"),
            ("Sach", "ZEC"),
            ("Mt", "MAT"),
            ("Matthäus", "MAT"),
            ("Apg", "ACT"),
            ("Röm", "ROM"),
            ("Roem", "ROM"),
            ("Römer", "ROM"),
            ("1. Kor", "1CO"),
            ("2Kön", "2KI"),
            ("2Koe", "2KI"),
            ("Hebr", "HEB"),
            ("Jak", "JAM"),
            ("1. Petr", "1PE"),
            ("1Joh", "1JO"),
            ("Offb", "REV"),
            ("Offenbarung", "REV"),
        ] {
            assert_eq!(code(typed, "de"), Some(book), "{typed}");
            assert_eq!(code(typed, ""), Some(book), "{typed} with no language preferred");
        }
        for (at, book) in BOOKS.iter().enumerate() {
            assert_eq!(find_book_in(book.german, "de"), Some(at), "{}", book.german);
            for short in book.german_short {
                assert_eq!(find_book_in(short, "de"), Some(at), "{short} should find {}", book.german);
            }
        }
        // A start is read in German first when German is preferred, and otherwise as before.
        assert_eq!(code("He", "de"), Some("EZE"));
        assert_eq!(code("He", "en"), Some("HEB"));
        assert_eq!(code("He", ""), Some("HEB"));
        assert_eq!(code("Ho", ""), Some("HOS"));
        assert_eq!(code("Ho", "de"), Some("SOL"), "Hoheslied");
        assert_eq!(code("Offen", "en"), Some("REV"), "a German start nothing else has");
        assert_eq!(suggest_books("Joh", "de", &["en"], 1)[0].1, "Johannes", "named in the language preferred");
    }

    #[test]
    fn spanish_names_and_short_forms_find_their_books() {
        let code = |typed: &str, preferred: &str| find_book_in(typed, preferred).map(|book| BOOKS[book].code);
        for (typed, book) in [
            ("Juan", "JOH"),
            ("Jn", "JOH"),
            ("Génesis", "GEN"),
            ("Genesis", "GEN"),
            ("Gn", "GEN"),
            ("Éxodo", "EXO"),
            ("Exodo", "EXO"),
            ("Éx", "EXO"),
            ("Jue", "JDG"),
            ("1 Samuel", "1SA"),
            ("1 S", "1SA"),
            ("1 Reyes", "1KI"),
            ("2 R", "2KI"),
            ("1 Crónicas", "1CH"),
            ("Salmos", "PSA"),
            ("Salmo", "PSA"),
            ("Sal", "PSA"),
            ("Proverbios", "PRO"),
            ("Eclesiastés", "ECC"),
            ("Cantares", "SOL"),
            ("Cantar de los Cantares", "SOL"),
            ("Isaías", "ISA"),
            ("Isaias", "ISA"),
            ("Ezequiel", "EZE"),
            ("Abdías", "OBA"),
            ("Sofonías", "ZEP"),
            ("Mateo", "MAT"),
            ("Mr", "MAR"),
            ("Lc", "LUK"),
            ("Hechos", "ACT"),
            ("Hch", "ACT"),
            ("Romanos", "ROM"),
            ("1 Corintios", "1CO"),
            ("1 Co", "1CO"),
            ("Gálatas", "GAL"),
            ("Gá", "GAL"),
            ("Efesios", "EPH"),
            ("Filipenses", "PHI"),
            ("Fil", "PHI"),
            ("Filemón", "PHM"),
            ("Hebreos", "HEB"),
            ("Santiago", "JAM"),
            ("Stg", "JAM"),
            ("1 Pedro", "1PE"),
            ("1 Juan", "1JO"),
            ("3 Jn", "3JO"),
            ("Judas", "JUD"),
            ("Apocalipsis", "REV"),
        ] {
            assert_eq!(code(typed, "es"), Some(book), "{typed}");
            assert_eq!(code(typed, ""), Some(book), "{typed} with no language preferred");
        }
        for (at, book) in BOOKS.iter().enumerate() {
            assert_eq!(find_book_in(book.spanish, "es"), Some(at), "{}", book.spanish);
            for short in book.spanish_short {
                assert_eq!(find_book_in(short, "es"), Some(at), "{short} should find {}", book.spanish);
            }
        }
        // A start is read in Spanish first when Spanish is preferred, and otherwise as before.
        assert_eq!(code("Ez", "es"), Some("EZE"), "Ezequiel");
        assert_eq!(code("Ez", "en"), Some("EZR"));
        assert_eq!(code("Ap", "es"), Some("REV"), "Apocalipsis");
        assert_eq!(code("Ap", ""), Some("ACT"), "Apostelgeschichte, as before");
        assert_eq!(code("He", "es"), Some("HEB"), "Hebreos, not Hechos");
        assert_eq!(code("He", "en"), Some("HEB"));
        assert_eq!(code("He", "de"), Some("EZE"), "still Hesekiel in German");
        assert_eq!(code("Jo", "es"), Some("JOS"), "Josué");
        assert_eq!(code("Ju", "en"), Some("JDG"));
        assert_eq!(code("Ju", "es"), Some("JDG"), "Jueces");
        assert_eq!(code("Juan", "en"), Some("JOH"));
        assert_eq!(suggest_books("Jua", "es", &[], 1)[0].1, "Juan", "named in the language preferred");
        assert_eq!(suggest_books("He", "es", &[], 1)[0].1, "Hebreos");
        // "Cantar de los Cantares" and its starts find Song of Songs while keeping "Cantares" shown.
        for start in ["Cantar", "Cantar de", "Cantar de los", "Cantar de los Cant"] {
            assert_eq!(code(start, "es"), Some("SOL"), "{start}");
        }
        assert_eq!(suggest_books("Cantar de", "es", &[], 1)[0].1, "Cantares", "the shown name stays Cantares");
        assert_eq!(book_name(book_by_standard_code("SNG").unwrap(), "es"), "Cantares");
        assert_eq!(book_by_written_name("Cantar de los Cantares"), book_by_standard_code("SNG"));
    }

    #[test]
    fn spanish_forms_never_change_what_a_form_typed_in_another_language_finds() {
        // What a form found before Spanish was added, and the languages it was said to be in:
        // an exact name or short form in English, Russian, Ukrainian or German (the language
        // preferred first), with every language it is exact in, else the first book whose name
        // starts with it (German starts first only when German is preferred), with every
        // language whose name for it starts so. The languages choose the Bible and its
        // numbering: a form said to be only Spanish reads the first Bible's verse numbers.
        let forms = |book: &Book, language: &str| -> (&'static str, &'static [&'static str]) {
            match language {
                "ru" => (book.russian, book.russian_short),
                "uk" => (book.ukrainian, book.ukrainian_short),
                "de" => (book.german, book.german_short),
                _ => (book.english, book.english_short),
            }
        };
        let others = ["en", "ru", "uk", "de"];
        let before = |typed: &str, preferred: &str| -> Option<(usize, Vec<&str>)> {
            let typed = plain(typed);
            let exact = |book: &Book, language: &str| {
                let (name, shorts) = forms(book, language);
                plain(name) == typed || is_short(shorts, &typed)
            };
            let starts = |book: &Book, language: &str| {
                let joins: &[&str] = match language {
                    "ru" => &["от", "к"],
                    "uk" => &["від", "до"],
                    _ => &[],
                };
                name_starts(forms(book, language).0, joins, &typed)
            };
            let exact_languages = |book: &Book| -> Vec<&str> {
                let found: Vec<&str> = others.into_iter().filter(|language| exact(book, language)).collect();
                if found.is_empty() { vec!["en"] } else { found }
            };
            let exact_book =
                BOOKS.iter().position(|book| others.contains(&preferred) && exact(book, preferred)).or_else(|| {
                    BOOKS.iter().position(|book| {
                        book.code.eq_ignore_ascii_case(&typed) || others.iter().any(|language| exact(book, language))
                    })
                });
            if let Some(found) = exact_book {
                return Some((found, exact_languages(&BOOKS[found])));
            }
            let found = (preferred == "de")
                .then(|| BOOKS.iter().position(|book| starts(book, "de")))
                .flatten()
                .or_else(|| {
                    BOOKS.iter().position(|book| ["en", "ru", "uk"].iter().any(|language| starts(book, language)))
                })
                .or_else(|| BOOKS.iter().position(|book| starts(book, "de")))?;
            Some((found, others.into_iter().filter(|language| starts(&BOOKS[found], language)).collect()))
        };
        let mut changed = Vec::new();
        for book in &BOOKS {
            for form in std::iter::once(book.spanish).chain(book.spanish_short.iter().copied()) {
                for preferred in ["", "en", "ru", "uk", "de"] {
                    let Some((was, was_in)) = before(form, preferred) else { continue };
                    let now = find_book_typed(form, preferred).map(|(at, said_in)| {
                        (BOOKS[at].code, said_in.into_iter().filter(|language| *language != "es").collect::<Vec<_>>())
                    });
                    if now != Some((BOOKS[was].code, was_in.clone())) {
                        changed.push(format!(
                            "{form} with {preferred:?} preferred: {now:?}, was {:?}",
                            (BOOKS[was].code, was_in)
                        ));
                    }
                }
            }
        }
        assert!(changed.is_empty(), "{changed:#?}");
    }

    #[test]
    fn spanish_names_starts_are_books_only_with_spanish_preferred() {
        let code = |typed: &str, language: &str| find_book_in(typed, language).map(|book| BOOKS[book].code);
        let allowed = ["en", "ru", "uk", "de"];
        for language in ["", "en", "ru", "uk", "de"] {
            assert_eq!(code("Can", language), None, "{language:?}");
            assert!(suggest_books("Can", language, &allowed, 3).is_empty(), "{language:?}");
            assert_eq!(code("Cantar de los", language), None, "{language:?}");
            assert!(suggest_books("Cantar de los", language, &allowed, 3).is_empty(), "{language:?}");
        }
        assert_eq!(code("Can", "es"), Some("SOL"));
        assert_eq!(suggest_books("Can", "es", &allowed, 1)[0].1, "Cantares");
        assert_eq!(suggest_books("Can", "en", &["es"], 1)[0].1, "Cantares");
        // Spanish names and short forms are read whatever is preferred.
        assert_eq!(code("Cantares", "en"), Some("SOL"));
        assert_eq!(code("Cantar de los Cantares", "en"), Some("SOL"));
        assert_eq!(code("Sal", "ru"), Some("PSA"));
        // The forms left out for English typing still find their books with Spanish preferred.
        for (typed, book) in
            [("1S", "1SA"), ("2S", "2SA"), ("Ne", "NEH"), ("Ec", "ECC"), ("Gá", "GAL"), ("1P", "1PE"), ("2P", "2PE")]
        {
            assert_eq!(
                find_book_typed(typed, "es").map(|(at, said_in)| (BOOKS[at].code, said_in.contains(&"es"))),
                Some((book, true)),
                "{typed}"
            );
        }
    }

    #[test]
    fn the_einheitsuebersetzungs_german_names_find_their_books_too() {
        let code = |typed: &str| find_book_in(typed, "de").map(|book| BOOKS[book].code);
        for (typed, book) in [
            ("Genesis", "GEN"),
            ("Exodus", "EXO"),
            ("Levitikus", "LEV"),
            ("Numeri", "NUM"),
            ("Deuteronomium", "DEU"),
            ("Ijob", "JOB"),
            ("Sprichwörter", "PRO"),
            ("Kohelet", "ECC"),
            ("Hohelied", "SOL"),
            ("Ezechiel", "EZE"),
            ("Joël", "JOE"),
            ("Obadja", "OBA"),
            ("Dtn", "DEU"),
            ("Koh", "ECC"),
        ] {
            assert_eq!(code(typed), Some(book), "{typed}");
        }
    }

    #[test]
    fn no_name_or_short_form_names_two_books() {
        // Every exact form, in any language, names one book only: a German or Spanish short form
        // that is an English, Russian or Ukrainian one too names the same book ("joh", "ps",
        // "jn"), never another.
        let mut seen: std::collections::HashMap<String, &str> = std::collections::HashMap::new();
        let mut clashes = Vec::new();
        for book in &BOOKS {
            let names = [book.english, book.russian, book.ukrainian, book.german, book.spanish].map(plain);
            let shorts = book
                .english_short
                .iter()
                .chain(book.russian_short)
                .chain(book.ukrainian_short)
                .chain(book.german_short)
                .chain(book.spanish_short)
                .map(|short| plain(short));
            for form in names.into_iter().chain(shorts) {
                if let Some(other) = seen.insert(form.clone(), book.code)
                    && other != book.code
                {
                    clashes.push(format!("{form}: {other} and {}", book.code));
                }
            }
        }
        // The two known before German came, and kept on purpose: a Russian Bible's 1 Samuel and 2
        // Samuel are "1 Царств" and "2 Царств", a Ukrainian Bible's 1 and 2 Kings "1 Царів" and
        // "2 Царів" (each read in the Bible's own language first).
        clashes.retain(|clash| !clash.starts_with("1цар") && !clash.starts_with("2цар"));
        assert!(clashes.is_empty(), "{clashes:#?}");
    }

    #[test]
    fn every_full_name_finds_its_book_whichever_language_is_preferred() {
        // The Bible page writes a passage's name back in the operator's language and reads it
        // again with the first Bible's language preferred: it must come back the same book.
        for (at, book) in BOOKS.iter().enumerate() {
            for name in [book.english, book.russian, book.ukrainian, book.german, book.spanish] {
                for preferred in ["", "en", "ru", "uk", "de", "es"] {
                    assert_eq!(find_book_in(name, preferred), Some(at), "{name} with {preferred:?} preferred");
                }
            }
            for language in LANGUAGES {
                assert_eq!(find_book_in(book_name(at, language), language), Some(at));
            }
        }
        assert_eq!(book_name(0, "fr"), "Genesis", "a language without names of its own is English");
    }

    #[test]
    fn a_short_form_is_read_in_the_language_of_the_bible_first() {
        let samuel = BOOKS.iter().position(|b| b.code == "1SA");
        let kings = BOOKS.iter().position(|b| b.code == "1KI");
        assert_eq!(find_book_in("1 Цар", "ru"), samuel);
        assert_eq!(find_book_in("1 Цар", "uk"), kings);
        assert_eq!(find_book("1 Цар"), samuel, "with no language, as before");
    }
}
