// SPDX-License-Identifier: GPL-3.0-or-later
//! The irregular plurals of Portuguese as their singulars, before the stemmer
//! (docs/specs/catalog/search.md, item 2c). Snowball takes the `s` of `gatos`, but leaves
//! `acoes` and `acao`, or `animais` and `animal`, as two words.

use tantivy::tokenizer::{Token, TokenFilter, TokenStream, Tokenizer};

/// The plurals in `is` whose singular ends in `il`: written like those of `el` (`moveis`)
/// or like words that are no plural (`lapis`), so each is listed.
const IN_IL: [&str; 44] = [
    "ageis",
    "ardis",
    "barris",
    "canis",
    "cantis",
    "civis",
    "covis",
    "dificeis",
    "doceis",
    "estereis",
    "estudantis",
    "faceis",
    "febris",
    "ferteis",
    "fosseis",
    "frageis",
    "funis",
    "futeis",
    "fuzis",
    "gentis",
    "habeis",
    "hostis",
    "imbecis",
    "infantis",
    "inuteis",
    "juvenis",
    "mercantis",
    "misseis",
    "perfis",
    "portateis",
    "projeteis",
    "pueris",
    "quadris",
    "reptis",
    "repteis",
    "senis",
    "servis",
    "sutis",
    "texteis",
    "uteis",
    "versateis",
    "verossimeis",
    "viris",
    "volateis",
];

/// The plurals in `ois` and `uis` of words in `ol` and `ul`; `bois`, `herois` and `depois`
/// are none.
const IN_OL: [&str; 11] = [
    "alcoois",
    "anzois",
    "azuis",
    "cachecois",
    "caracois",
    "espanhois",
    "farois",
    "girassois",
    "lencois",
    "rouxinois",
    "sois",
];

/// The plurals in `aes` of words in `ao`; `maes` is not one, nor are the family names.
const IN_AO: [&str; 10] = [
    "alemaes",
    "caes",
    "capitaes",
    "catalaes",
    "charlataes",
    "escrivaes",
    "guardiaes",
    "paes",
    "sacristaes",
    "tabeliaes",
];

/// Words written like a plural that stay as they are: names (`Minas Gerais`, `Morais`,
/// `Martins`, `Rubens`) that would bring every `geral`, `moral`, `Martim` and `Rubem`, words
/// whose singular is another one (`samurais`), and words with no singular.
const KEPT: [&str; 11] = [
    "anais", "bonsais", "demais", "gerais", "haicais", "jamais", "martins", "morais", "parabens",
    "rubens", "samurais",
];

/// The shortest word read as a plural: `pais`, `mais`, `leis`, `reis` and `seis` are none.
const SHORTEST: usize = 5;

/// The singular of `word`, lower-cased and without accents, when it is one of these plurals.
fn singular(word: &str) -> Option<String> {
    let with = |ending: usize, singular: &str| {
        word.get(..word.len().checked_sub(ending)?)
            .map(|stem| format!("{stem}{singular}"))
    };
    if KEPT.contains(&word) {
        return None;
    }
    if IN_IL.contains(&word) {
        return if word.ends_with("eis") {
            with(3, "il")
        } else {
            with(1, "l")
        };
    }
    if IN_OL.contains(&word) {
        return with(2, "l");
    }
    if IN_AO.contains(&word) {
        return with(3, "ao");
    }
    // `bens`, `sons` and `fins` are short and regular.
    for (plural, letter) in [("ens", "m"), ("ins", "m"), ("ons", "m"), ("uns", "m")] {
        if word.len() > plural.len() && word.ends_with(plural) {
            return with(2, letter);
        }
    }
    if word.len() < SHORTEST {
        return None;
    }
    [("oes", 3, "ao"), ("ais", 2, "l"), ("eis", 2, "l")]
        .into_iter()
        .find(|(plural, _, _)| word.ends_with(plural))
        .and_then(|(_, ending, letters)| with(ending, letters))
}

/// Puts the singular in place of each plural of [`singular`]. It reads words in lower case
/// and without accents, so it comes after both filters and before the stemmer.
#[derive(Clone)]
pub(crate) struct Singulars;

impl TokenFilter for Singulars {
    type Tokenizer<T: Tokenizer> = SingularsOf<T>;

    fn transform<T: Tokenizer>(self, tokenizer: T) -> SingularsOf<T> {
        SingularsOf(tokenizer)
    }
}

#[derive(Clone)]
pub(crate) struct SingularsOf<T>(T);

impl<T: Tokenizer> Tokenizer for SingularsOf<T> {
    type TokenStream<'a> = SingularStream<T::TokenStream<'a>>;

    fn token_stream<'a>(&'a mut self, text: &'a str) -> Self::TokenStream<'a> {
        SingularStream(self.0.token_stream(text))
    }
}

pub(crate) struct SingularStream<S>(S);

impl<S: TokenStream> TokenStream for SingularStream<S> {
    fn advance(&mut self) -> bool {
        if !self.0.advance() {
            return false;
        }
        // Most words end in another letter: they are not looked up.
        if self.0.token().text.ends_with('s')
            && let Some(singular) = singular(&self.0.token().text)
        {
            self.0.token_mut().text = singular;
        }
        true
    }

    fn token(&self) -> &Token {
        self.0.token()
    }

    fn token_mut(&mut self) -> &mut Token {
        self.0.token_mut()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TantivyIndex;
    use elzevir_app::parallelism::Parallelism;

    /// `text` as the index keeps it.
    fn kept(text: &str) -> Vec<String> {
        let index = TantivyIndex::in_memory(Parallelism::Serial).unwrap();
        let mut analyzer = index.index.tokenizers().get(crate::schema::FOLDED).unwrap();
        let mut stream = analyzer.token_stream(text);
        let mut words = Vec::new();
        while let Some(token) = stream.next() {
            words.push(token.text.clone());
        }
        words
    }

    #[test]
    fn a_plural_and_its_singular_are_one_word() {
        for (one, many) in [
            ("ação", "ações"),
            ("animal", "animais"),
            ("papel", "papéis"),
            ("canção", "canções"),
            ("leão", "leões"),
            ("pão", "pães"),
            ("mulher", "mulheres"),
            ("flor", "flores"),
            ("luz", "luzes"),
            ("jovem", "jovens"),
            ("país", "países"),
            ("difícil", "difíceis"),
            ("imóvel", "imóveis"),
            ("mês", "meses"),
            ("cidadão", "cidadãos"),
            ("coração", "corações"),
            ("homem", "homens"),
            ("fácil", "fáceis"),
            ("lençol", "lençóis"),
            ("irmão", "irmãos"),
            ("aluno", "alunos"),
            ("pessoa", "pessoas"),
            ("nação", "nações"),
            ("hotel", "hotéis"),
            ("sol", "sóis"),
            ("mal", "males"),
            ("jardim", "jardins"),
            ("som", "sons"),
            ("álbum", "álbuns"),
            ("perfil", "perfis"),
        ] {
            assert_eq!(kept(one), kept(many), "{one} / {many}");
        }
    }

    #[test]
    fn words_that_only_look_like_plurals_stay() {
        for (one, other) in [
            ("geral", "Gerais"),
            ("moral", "Morais"),
            ("Martim", "Martins"),
            ("Rubem", "Rubens"),
            ("anal", "anais"),
            ("pal", "pais"),
            ("mão", "mães"),
            ("lapil", "lápis"),
            ("herol", "heróis"),
        ] {
            assert_ne!(kept(one), kept(other), "{one} / {other}");
        }
    }
}
