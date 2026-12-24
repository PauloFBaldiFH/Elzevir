// SPDX-License-Identifier: GPL-3.0-or-later
//! What a suggestion at each keystroke would cost (`T-MED-04`, before `W4-20`): headings
//! typed letter by letter against the authorities' index, and titles against the catalog's,
//! with the rows read from the store. The results and what they decide are in
//! `docs/performance/t-med-04-suggestions.md`. Run with
//! `cargo bench -p elzevir --bench suggestions`; the catalog is the one of the `opac` bench,
//! with the same variables: `ELZEVIR_BENCH_DIR`, `ELZEVIR_BENCH_RECORDS` and
//! `ELZEVIR_BENCH_TERMS` (`distinct` gives as many headings as a real catalog has). It
//! asserts nothing, because speed depends on the machine.
#![expect(
    clippy::unwrap_used,
    clippy::print_stdout,
    clippy::float_arithmetic,
    reason = "benchmark binary: fails loudly and prints its measurements"
)]

use std::num::NonZeroUsize;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use elzevir_app::authority_search::{
    AuthorityDocument, AuthorityDocuments, IndexedSuggestions, index_authorities_until,
};
use elzevir_app::authority_unlink::LinkedAuthority;
use elzevir_app::opac::{self, OpacSearch};
use elzevir_app::search::{SearchError, SearchIndex, SearchQuery, SearchScope};
use elzevir_app::suggestions::AuthoritySuggestions;
use elzevir_search::{TantivyAuthorities, TantivyIndex};
use elzevir_store::ElzevirStore;

#[expect(dead_code, reason = "this bench asks the ports, with no web server")]
mod catalog;

#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

/// How many headings, and how many titles, are typed.
const TYPED: usize = 60;
/// The letters typed of each: a person has chosen or pressed `Enter` before that.
const LETTERS: usize = 14;
/// How many suggestions each question asks for.
const SHOWN: usize = 6;
/// People who type at the same moment in the last table.
const PEOPLE: usize = 4;

fn main() {
    // `cargo bench` passes `--bench`; test runners that list every target get nothing.
    if !std::env::args().any(|arg| arg == "--bench") {
        return;
    }
    let temporary = tempfile::tempdir().unwrap();
    let kept = catalog::kept_directory();
    let directory = kept.as_deref().unwrap_or(temporary.path());
    let (store, mut index, _) = catalog::open_or_build(
        directory,
        catalog::records_asked(),
        catalog::Terms::from_env(),
    );
    // Whoever types has not finished the word.
    index.complete_words(true);
    let store = Arc::new(store);
    let authorities = IndexedSuggestions {
        index: Arc::new(authorities(directory, &store)),
        rows: Arc::clone(&store),
    };
    let names = keystrokes(&(0..TYPED).map(|n| person(spread(n))).collect::<Vec<_>>());
    let topics = keystrokes(&(0..TYPED).map(|n| topic(spread(n))).collect::<Vec<_>>());
    let titles = keystrokes(&titles_of(directory));
    // Whoever types in the bar does not say which of the three it is.
    let mixed = [titles.as_slice(), &names, &topics].concat();
    let search = Search {
        index,
        store,
        authorities,
    };

    println!();
    println!("| Question | Letters | Runs | p50 ms | p95 ms | p99 ms | slowest ms |");
    println!("|---|---|---|---|---|---|---|");
    let questions: [(&str, &[String], Ask); 5] = [
        ("agents by heading", &names, Search::agents),
        ("subjects by heading", &topics, Search::subjects),
        ("titles, index alone", &titles, Search::titles),
        ("titles, a page of 20 with its rows", &titles, Search::page),
        (
            "titles, agents and subjects together",
            &mixed,
            Search::together,
        ),
    ];
    for (name, typed, ask) in questions {
        for (letters, longest) in [("2", 2), ("3 and 4", 4), ("5 to 14", LETTERS)] {
            let shortest = [2, 3, 5].into_iter().rfind(|least| *least <= longest);
            let within = |text: &&String| {
                let count = text.chars().count();
                shortest.is_some_and(|least| count >= least) && count <= longest
            };
            let texts: Vec<&String> = typed.iter().filter(within).collect();
            report(
                name,
                letters,
                texts.iter().map(|text| timed(&search, ask, text)),
            );
        }
    }
    let busy = std::thread::scope(|scope| {
        let people: Vec<_> = (0..PEOPLE)
            .map(|person| {
                let (search, mixed) = (&search, &mixed);
                scope.spawn(move || {
                    let mine = mixed.iter().skip(person).step_by(PEOPLE);
                    mine.map(|text| timed(search, Search::together, text))
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        people
            .into_iter()
            .flat_map(|person| person.join().unwrap())
            .collect::<Vec<_>>()
    });
    report("the same, four people at once", "2 to 14", busy.into_iter());
}

/// A question of [`Search`] about the text typed.
type Ask = fn(&Search, &str);

/// What answers a keystroke.
struct Search {
    index: TantivyIndex,
    store: Arc<ElzevirStore>,
    authorities: IndexedSuggestions<TantivyAuthorities, ElzevirStore>,
}

impl Search {
    fn agents(&self, text: &str) {
        self.authorities.agents(text, SHOWN).unwrap();
    }

    fn subjects(&self, text: &str) {
        self.authorities.subjects(text, SHOWN).unwrap();
    }

    fn titles(&self, text: &str) {
        let asked = SearchQuery::words(text);
        self.index
            .search(&asked, SearchScope::Staff, 0, SHOWN)
            .unwrap();
    }

    /// The nearest that exists to the rows of the titles found: a whole page of them.
    fn page(&self, text: &str) {
        let asked = OpacSearch {
            text,
            page: 1,
            ..OpacSearch::default()
        };
        opac::search(&self.index, &*self.store, None, &asked).unwrap();
    }

    fn together(&self, text: &str) {
        self.page(text);
        self.agents(text);
        self.subjects(text);
    }
}

/// The authorities' index of the catalog in `directory`, kept beside the catalog's.
fn authorities(directory: &Path, store: &ElzevirStore) -> TantivyAuthorities {
    let path = directory.join("authorities-named");
    std::fs::create_dir_all(&path).unwrap();
    let index = TantivyAuthorities::open(&path).unwrap();
    let started = Instant::now();
    let batch = NonZeroUsize::new(50_000).unwrap();
    let report = index_authorities_until(store, &Named(store), &index, batch, || false).unwrap();
    println!(
        "indexed {} authorities in {:.0} s",
        report.indexed,
        started.elapsed().as_secs_f64()
    );
    index
}

/// The most common surnames first: the first few are those of a large part of the names.
const SURNAMES: [&str; 40] = [
    "Silva",
    "Santos",
    "Oliveira",
    "Souza",
    "Lima",
    "Pereira",
    "Ferreira",
    "Costa",
    "Rodrigues",
    "Almeida",
    "Nascimento",
    "Alves",
    "Carvalho",
    "Araújo",
    "Ribeiro",
    "Barbosa",
    "Rocha",
    "Martins",
    "Gomes",
    "Andrade",
    "Moreira",
    "Cardoso",
    "Teixeira",
    "Machado",
    "Correia",
    "Mendes",
    "Freitas",
    "Vieira",
    "Monteiro",
    "Moura",
    "Campos",
    "Batista",
    "Dias",
    "Castro",
    "Cavalcanti",
    "Azevedo",
    "Pinto",
    "Rezende",
    "Sampaio",
    "Veríssimo",
];

/// Forenames of the fictional people.
const FORENAMES: [&str; 32] = [
    "Maria",
    "José",
    "Ana",
    "João",
    "Antônio",
    "Francisca",
    "Carlos",
    "Paula",
    "Pedro",
    "Adriana",
    "Lucas",
    "Juliana",
    "Luiz",
    "Márcia",
    "Marcos",
    "Fernanda",
    "Gabriel",
    "Patrícia",
    "Rafael",
    "Aline",
    "Daniel",
    "Sandra",
    "Marcelo",
    "Camila",
    "Bruno",
    "Amanda",
    "Eduardo",
    "Bruna",
    "Felipe",
    "Jéssica",
    "Raimundo",
    "Letícia",
];

/// What the fictional subjects are about, the most common first.
const TOPICS: [&str; 32] = [
    "Literatura",
    "História",
    "Educação",
    "Direito",
    "Brasil",
    "Ensino",
    "Poesia",
    "Arte",
    "Administração",
    "Matemática",
    "Psicologia",
    "Filosofia",
    "Religião",
    "Música",
    "Crianças",
    "Saúde",
    "Economia",
    "Política",
    "Geografia",
    "Biologia",
    "Química",
    "Física",
    "Medicina",
    "Teatro",
    "Cinema",
    "Contos",
    "Agricultura",
    "Arquitetura",
    "Bibliotecas",
    "Folclore",
    "Esportes",
    "Culinária",
];

/// One word of `words`, the first ones far more often than the last. `seed` moves on, so
/// that the next word of the same heading is another draw.
fn drawn<'a>(words: &[&'a str], seed: &mut u64) -> &'a str {
    // An odd constant with no pattern of its own (splitmix64), so that neighbouring ids
    // draw words with nothing in common.
    *seed = seed.wrapping_add(0x9e37_79b9_7f4a_7c15);
    let mut mixed = *seed;
    mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    let count = u64::try_from(words.len()).unwrap();
    // The product of two even draws leans to the start of the list.
    let place = (mixed >> 33) % count * ((mixed & 0xffff_ffff) % count) / count;
    words.get(usize::try_from(place).unwrap()).unwrap()
}

/// The heading of the fictional person `id`.
fn person(id: i64) -> String {
    let mut seed = id.unsigned_abs();
    let (last, first) = (drawn(&SURNAMES, &mut seed), drawn(&FORENAMES, &mut seed));
    let middle = drawn(&SURNAMES, &mut seed);
    format!("{last}, {first} {middle}, {}-", 1850 + id % 150)
}

/// The heading of the fictional subject `id`.
fn topic(id: i64) -> String {
    let mut seed = id.unsigned_abs();
    let (about, of) = (drawn(&TOPICS, &mut seed), drawn(&TOPICS, &mut seed));
    let place = drawn(&SURNAMES, &mut seed);
    format!("{about} e {of} -- {place} -- {}", 1850 + id % 150)
}

/// The ids whose headings are typed, spread over the catalog.
fn spread(n: usize) -> i64 {
    i64::try_from(n).unwrap() * 331 + 7
}

/// The store's authorities under the names of [`person`] and [`topic`]: the catalog's own
/// distinct headings all begin with the same word, which no real catalog does.
struct Named<'a>(&'a ElzevirStore);

impl AuthorityDocuments for Named<'_> {
    fn authority_documents(
        &self,
        authorities: &[LinkedAuthority],
    ) -> Result<Vec<(LinkedAuthority, Option<AuthorityDocument>)>, SearchError> {
        let mut documents = self.0.authority_documents(authorities)?;
        for document in documents.iter_mut().filter_map(|(_, found)| found.as_mut()) {
            document.heading = match document.authority {
                LinkedAuthority::Agent(id) => person(id.0),
                LinkedAuthority::Subject(id) => topic(id.0),
            };
        }
        Ok(documents)
    }
}

/// [`TYPED`] titles spread over the whole catalog, the same in every run.
fn titles_of(directory: &Path) -> Vec<String> {
    let connection = rusqlite::Connection::open(directory.join("elzevir.db")).unwrap();
    let mut read = connection
        .prepare("SELECT title FROM works WHERE id >= ?1 ORDER BY id LIMIT 1")
        .unwrap();
    (0..TYPED)
        .map(|n| read.query_row([spread(n)], |row| row.get(0)).unwrap())
        .collect()
}

/// Every text a person passes through while typing each of `texts`, from the second letter.
fn keystrokes(texts: &[String]) -> Vec<String> {
    texts
        .iter()
        .flat_map(|text| {
            let letters: Vec<char> = text.chars().take(LETTERS).collect();
            (2..=letters.len())
                .map(|count| letters.iter().take(count).collect())
                .collect::<Vec<String>>()
        })
        // The space after a word asks what the word asked.
        .filter(|text| !text.ends_with(' '))
        .collect()
}

fn timed(search: &Search, ask: Ask, text: &str) -> Duration {
    let started = Instant::now();
    ask(search, text);
    started.elapsed()
}

fn report(question: &str, letters: &str, samples: impl Iterator<Item = Duration>) {
    let mut samples: Vec<Duration> = samples.collect();
    samples.sort_unstable();
    // Nearest rank: the sample below which `percent` of the samples fall.
    let at = |percent: usize| {
        let rank = (samples.len() * percent).div_ceil(100).max(1);
        samples.get(rank - 1).unwrap().as_secs_f64() * 1000.0
    };
    println!(
        "| {question} | {letters} | {} | {:.2} | {:.2} | {:.2} | {:.2} |",
        samples.len(),
        at(50),
        at(95),
        at(99),
        at(100)
    );
}
