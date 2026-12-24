// SPDX-License-Identifier: GPL-3.0-or-later
//! A validator of OAI-PMH repositories, with the rules of the protocol
//! (<https://www.openarchives.org/OAI/openarchivesprotocol.html>) a harvester relies on.
//! It asks and reads only through HTTP, so it knows nothing of how the answers are made.

use std::collections::{BTreeMap, BTreeSet};

use quick_xml::events::Event;
use quick_xml::name::ResolveResult;
use quick_xml::reader::NsReader;

const OAI: &str = "http://www.openarchives.org/OAI/2.0/";
/// More pages than any repository of the tests has.
const MOST_PAGES: usize = 1_000;

/// An element with the namespace of its name resolved.
#[derive(Debug, Default)]
pub(crate) struct Element {
    namespace: String,
    name: String,
    attributes: BTreeMap<String, String>,
    text: String,
    children: Vec<Element>,
}

impl Element {
    /// The document element of `xml`, which has to be well formed.
    fn parse(xml: &str) -> Self {
        let mut reader = NsReader::from_str(xml);
        let mut open = vec![Self::default()];
        loop {
            let (namespace, event) = reader.read_resolved_event().unwrap();
            let namespace = match namespace {
                ResolveResult::Bound(bound) => String::from_utf8(bound.0.to_vec()).unwrap(),
                ResolveResult::Unbound => String::new(),
                ResolveResult::Unknown(prefix) => panic!("prefix {prefix:?} is not declared"),
            };
            match event {
                Event::Start(ref start) | Event::Empty(ref start) => {
                    let element = Self {
                        namespace,
                        name: String::from_utf8(start.local_name().as_ref().to_vec()).unwrap(),
                        attributes: start
                            .attributes()
                            .map(|attribute| {
                                let attribute = attribute.unwrap();
                                let value = std::str::from_utf8(&attribute.value).unwrap();
                                (
                                    String::from_utf8(attribute.key.as_ref().to_vec()).unwrap(),
                                    quick_xml::escape::unescape(value).unwrap().into_owned(),
                                )
                            })
                            .collect(),
                        ..Self::default()
                    };
                    if matches!(event, Event::Start(_)) {
                        open.push(element);
                    } else {
                        open.last_mut().unwrap().children.push(element);
                    }
                }
                Event::End(_) => {
                    let done = open.pop().unwrap();
                    open.last_mut().unwrap().children.push(done);
                }
                Event::Text(text) => {
                    let text = std::str::from_utf8(&text).unwrap();
                    open.last_mut().unwrap().text.push_str(text);
                }
                Event::GeneralRef(reference) => {
                    let whole = format!("&{};", std::str::from_utf8(&reference).unwrap());
                    let text = quick_xml::escape::unescape(&whole).unwrap().into_owned();
                    open.last_mut().unwrap().text.push_str(&text);
                }
                Event::Eof => break,
                _ => {}
            }
        }
        assert_eq!(open.len(), 1, "every element is closed");
        let mut document = open.remove(0);
        assert_eq!(document.children.len(), 1, "one document element");
        document.children.remove(0)
    }

    fn all<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Self> {
        self.children
            .iter()
            .filter(move |child| child.name == name && child.namespace == self.namespace)
    }

    fn one<'a>(&'a self, name: &'a str) -> &'a Self {
        let mut found = self.all(name);
        let first = found
            .next()
            .unwrap_or_else(|| panic!("{} has no {name}", self.name));
        assert!(found.next().is_none(), "{} has two {name}", self.name);
        first
    }

    fn texts(&self, name: &str) -> Vec<String> {
        self.all(name).map(|child| child.text.clone()).collect()
    }
}

/// What a header says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Header {
    pub(crate) identifier: String,
    pub(crate) datestamp: String,
    pub(crate) deleted: bool,
    pub(crate) sets: Vec<String>,
}

impl Header {
    fn of(element: &Element) -> Self {
        let deleted = match element.attributes.get("status").map(String::as_str) {
            None => false,
            Some("deleted") => true,
            Some(other) => panic!("status {other}"),
        };
        Self {
            identifier: element.one("identifier").text.clone(),
            datestamp: element.one("datestamp").text.clone(),
            deleted,
            sets: element.texts("setSpec"),
        }
    }
}

/// Sends the arguments of a request and gives the document.
type Fetch = dyn Fn(&[(&str, &str)]) -> String;

/// The repository asked through `fetch`.
pub(crate) struct Validator {
    fetch: Box<Fetch>,
}

impl Validator {
    pub(crate) fn new(fetch: impl Fn(&[(&str, &str)]) -> String + 'static) -> Self {
        Self {
            fetch: Box::new(fetch),
        }
    }

    /// The document of `arguments`, with what every answer has.
    fn ask(&self, arguments: &[(&str, &str)]) -> Element {
        let document = Element::parse(&(self.fetch)(arguments));
        assert_eq!(
            (document.namespace.as_str(), document.name.as_str()),
            (OAI, "OAI-PMH")
        );
        assert_eq!(document.children[0].name, "responseDate");
        assert_eq!(document.children[1].name, "request");
        assert!(is_second(&document.one("responseDate").text));
        let request = document.one("request");
        let bad = document
            .all("error")
            .any(|error| ["badVerb", "badArgument"].contains(&error.attributes["code"].as_str()));
        let echoed: BTreeMap<String, String> = if bad {
            BTreeMap::new()
        } else {
            arguments
                .iter()
                .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
                .collect()
        };
        assert_eq!(request.attributes, echoed, "the arguments are said back");
        document
    }

    /// The element of the verb.
    fn answer(&self, arguments: &[(&str, &str)]) -> Element {
        let mut document = self.ask(arguments);
        assert_eq!(document.children.len(), 3, "{arguments:?}: {document:?}");
        let body = document.children.remove(2);
        assert_eq!(body.name, arguments[0].1, "{body:?}");
        body
    }

    /// The error codes of a refused request.
    pub(crate) fn errors(&self, arguments: &[(&str, &str)]) -> Vec<String> {
        let document = self.ask(arguments);
        document
            .children
            .iter()
            .skip(2)
            .map(|error| {
                assert_eq!(error.name, "error", "{arguments:?}: {error:?}");
                error.attributes["code"].clone()
            })
            .collect()
    }

    /// Every element of a list, following its tokens.
    fn list(&self, arguments: &[(&str, &str)]) -> Vec<Element> {
        let verb = arguments[0];
        let mut page = self.answer(arguments);
        let mut found = Vec::new();
        for turn in 0..MOST_PAGES {
            let before = found.len();
            let (tokens, lines): (Vec<Element>, Vec<Element>) = page
                .children
                .into_iter()
                .partition(|child| child.name == "resumptionToken");
            assert!(!lines.is_empty(), "a page has something");
            found.extend(lines);
            assert!(tokens.len() <= 1);
            let Some(token) = tokens.first() else {
                assert_eq!(turn, 0, "a list in pages ends with an empty token");
                return found;
            };
            if let Some(cursor) = token.attributes.get("cursor") {
                assert_eq!(*cursor, before.to_string());
            }
            if token.text.is_empty() {
                assert!(turn > 0, "a whole list has no token");
                return found;
            }
            let next = [verb, ("resumptionToken", token.text.as_str())];
            page = self.answer(&next);
            // A token can be sent again, when the answer was lost on the way.
            assert_eq!(headers_in(&page), headers_in(&self.answer(&next)));
        }
        panic!("the list never ends");
    }

    /// The headers of `ListIdentifiers` with `more` arguments.
    pub(crate) fn headers(&self, prefix: &str, more: &[(&str, &str)]) -> Vec<Header> {
        let mut arguments = vec![("verb", "ListIdentifiers"), ("metadataPrefix", prefix)];
        arguments.extend(more);
        let headers: Vec<Header> = self.list(&arguments).iter().map(Header::of).collect();
        let identifiers: BTreeSet<&str> = headers
            .iter()
            .map(|header| header.identifier.as_str())
            .collect();
        assert_eq!(identifiers.len(), headers.len(), "no record comes twice");
        headers
    }

    /// The `setSpec` of every set; none when the repository has no sets.
    pub(crate) fn sets(&self) -> BTreeSet<String> {
        let document = self.ask(&[("verb", "ListSets")]);
        if document.all("error").next().is_some() {
            assert_eq!(document.one("error").attributes["code"], "noSetHierarchy");
            return BTreeSet::new();
        }
        let list = document.one("ListSets");
        let specs: Vec<String> = list
            .all("set")
            .map(|set| {
                assert!(!set.one("setName").text.is_empty());
                for description in set.all("setDescription") {
                    assert_eq!(description.children.len(), 1);
                    assert_ne!(description.children[0].namespace, OAI);
                }
                set.one("setSpec").text.clone()
            })
            .collect();
        assert!(!specs.is_empty());
        for spec in &specs {
            assert!(spec.split(':').all(|level| {
                !level.is_empty()
                    && level
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || "-_.!~*'()".contains(c))
            }));
        }
        let unique: BTreeSet<String> = specs.iter().cloned().collect();
        assert_eq!(unique.len(), specs.len());
        unique
    }

    /// Runs every rule.
    pub(crate) fn validate(&self) {
        let earliest = self.identify();
        let formats = self.formats();
        let sets = self.sets();
        let all = self.headers("oai_dc", &[]);
        for header in &all {
            assert!(is_second(&header.datestamp), "{header:?}");
            assert!(header.datestamp >= earliest, "{header:?}");
            assert!(
                header.sets.iter().all(|set| sets.contains(set)),
                "{header:?}"
            );
        }
        for (prefix, namespace) in &formats {
            assert_eq!(self.headers(prefix, &[]), all, "{prefix}");
            self.records(prefix, namespace, &all);
        }
        self.selective_by_date(&all);
        for set in &sets {
            self.selective_by_set(set, &all);
        }
        self.refusals(&all, &sets);
    }

    /// `Identify`; gives the earliest datestamp.
    fn identify(&self) -> String {
        let identify = self.answer(&[("verb", "Identify")]);
        let order: Vec<&str> = identify.children.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(
            order[..4],
            ["repositoryName", "baseURL", "protocolVersion", "adminEmail"]
        );
        assert_eq!(identify.one("protocolVersion").text, "2.0");
        assert!(
            identify
                .texts("adminEmail")
                .iter()
                .all(|email| email.contains('@'))
        );
        assert_eq!(identify.one("granularity").text, "YYYY-MM-DDThh:mm:ssZ");
        assert!(
            ["no", "transient", "persistent"]
                .contains(&identify.one("deletedRecord").text.as_str())
        );
        let whole = self.ask(&[("verb", "Identify")]);
        assert_eq!(identify.one("baseURL").text, whole.one("request").text);
        let earliest = identify.one("earliestDatestamp").text.clone();
        assert!(is_second(&earliest));
        earliest
    }

    /// The formats, each with its namespace.
    fn formats(&self) -> Vec<(String, String)> {
        let formats: Vec<(String, String)> = self
            .answer(&[("verb", "ListMetadataFormats")])
            .all("metadataFormat")
            .map(|format| {
                let schema = &format.one("schema").text;
                assert!(schema.starts_with("http") && !schema.contains(' '));
                (
                    format.one("metadataPrefix").text.clone(),
                    format.one("metadataNamespace").text.clone(),
                )
            })
            .collect();
        assert!(formats.iter().any(|(prefix, namespace)| {
            prefix == "oai_dc" && namespace == "http://www.openarchives.org/OAI/2.0/oai_dc/"
        }));
        formats
    }

    /// `ListRecords` says of each record what `ListIdentifiers` said, with its metadata, and
    /// `GetRecord` says the same of the first and of the deleted ones.
    fn records(&self, prefix: &str, namespace: &str, all: &[Header]) {
        let records = self.list(&[("verb", "ListRecords"), ("metadataPrefix", prefix)]);
        assert_eq!(records.len(), all.len());
        let mut asked = 0;
        for (record, header) in records.iter().zip(all) {
            is_record(record, header, prefix, namespace);
            if asked < 3 || header.deleted {
                asked += 1;
                let got = self.answer(&[
                    ("verb", "GetRecord"),
                    ("identifier", &header.identifier),
                    ("metadataPrefix", prefix),
                ]);
                is_record(got.one("record"), header, prefix, namespace);
            }
        }
    }

    /// `from` and `until` include their ends, by day and by second.
    fn selective_by_date(&self, all: &[Header]) {
        let dates: BTreeSet<&str> = all.iter().map(|h| h.datestamp.as_str()).collect();
        for date in [dates.first().unwrap(), dates.last().unwrap()] {
            for bound in [*date, date.split('T').next().unwrap()] {
                let expected: Vec<&Header> = all
                    .iter()
                    .filter(|header| header.datestamp.starts_with(bound))
                    .collect();
                let found = self.headers("oai_dc", &[("from", bound), ("until", bound)]);
                assert_eq!(found.iter().collect::<Vec<_>>(), expected, "{bound}");
            }
        }
        let none = [
            ("verb", "ListIdentifiers"),
            ("metadataPrefix", "oai_dc"),
            ("until", "0001-01-02"),
        ];
        assert_eq!(self.errors(&none), ["noRecordsMatch"]);
    }

    /// A set has every record that names it or one below it, and nothing else but what left.
    fn selective_by_set(&self, set: &str, all: &[Header]) {
        let below = format!("{set}:");
        let within = |header: &Header| {
            header
                .sets
                .iter()
                .any(|spec| spec == set || spec.starts_with(&below))
        };
        let listed = [
            ("verb", "ListIdentifiers"),
            ("metadataPrefix", "oai_dc"),
            ("set", set),
        ];
        let document = self.ask(&listed);
        let found = if document.all("error").next().is_some() {
            assert_eq!(document.one("error").attributes["code"], "noRecordsMatch");
            Vec::new()
        } else {
            self.headers("oai_dc", &[("set", set)])
        };
        assert!(found.iter().all(within), "{set}: {found:?}");
        let present = |headers: &[Header]| {
            headers
                .iter()
                .filter(|header| !header.deleted && within(header))
                .map(|header| header.identifier.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(present(&found), present(all), "{set}");
    }

    /// Each illegal request has the error the protocol gives it.
    fn refusals(&self, all: &[Header], sets: &BTreeSet<String>) {
        let list = [("verb", "ListIdentifiers"), ("metadataPrefix", "oai_dc")];
        let get = ("verb", "GetRecord");
        let known = ("identifier", all[0].identifier.as_str());
        let unknown_set = if sets.is_empty() {
            "noSetHierarchy"
        } else {
            "noRecordsMatch"
        };
        let cases: Vec<(Vec<(&str, &str)>, &str)> = vec![
            (vec![], "badVerb"),
            (vec![("verb", "junk")], "badVerb"),
            (vec![list[0], list[0]], "badVerb"),
            (vec![("verb", "Identify"), ("test", "1")], "badArgument"),
            (vec![list[0]], "badArgument"),
            (vec![get, known], "badArgument"),
            (vec![get, list[1]], "badArgument"),
            (
                vec![get, known, ("metadataPrefix", "really_wrong")],
                "cannotDisseminateFormat",
            ),
            (
                vec![get, ("identifier", "really_wrong_id"), list[1]],
                "idDoesNotExist",
            ),
            (
                vec![list[0], ("resumptionToken", "junk")],
                "badResumptionToken",
            ),
            (
                vec![list[0], list[1], ("resumptionToken", "junk")],
                "badArgument",
            ),
            (vec![list[0], list[1], ("from", "junk")], "badArgument"),
            (
                vec![
                    list[0],
                    list[1],
                    ("from", "2002-02-05"),
                    ("until", "2002-02-06T05:35:00Z"),
                ],
                "badArgument",
            ),
            (
                vec![
                    list[0],
                    list[1],
                    ("from", "2002-02-06"),
                    ("until", "2002-02-05"),
                ],
                "badArgument",
            ),
            (vec![list[0], list[1], ("set", "no-such-set")], unknown_set),
            (vec![list[0], list[1], ("set", "a::b")], "badArgument"),
            (
                vec![("verb", "ListSets"), ("resumptionToken", "junk")],
                "badResumptionToken",
            ),
        ];
        for (arguments, code) in cases {
            // More than one rule may be broken at once.
            let errors = self.errors(&arguments);
            assert!(
                errors.iter().any(|e| e == code),
                "{arguments:?}: {errors:?}"
            );
        }
    }
}

/// The headers of one page, of either list.
fn headers_in(page: &Element) -> Vec<Header> {
    page.children
        .iter()
        .filter(|line| line.name != "resumptionToken")
        .map(|line| match line.name.as_str() {
            "record" => Header::of(line.one("header")),
            _ => Header::of(line),
        })
        .collect()
}

/// A record has the `header` told of it, and one element of its format unless deleted.
fn is_record(record: &Element, header: &Header, prefix: &str, namespace: &str) {
    assert_eq!(Header::of(record.one("header")), *header);
    if header.deleted {
        assert_eq!(record.children.len(), 1, "{header:?}");
        return;
    }
    let metadata = record.one("metadata");
    assert_eq!(metadata.children.len(), 1);
    let root = &metadata.children[0];
    let held = root.namespace == namespace
        // RDF is one element of its own around those of the ontology.
        || root.name == "RDF" && root.children.iter().all(|node| node.namespace == namespace);
    assert!(held, "{prefix}: {} is not of {namespace}", root.name);
}

/// Whether `text` is a UTC time to the second.
fn is_second(text: &str) -> bool {
    text.len() == 20 && text.ends_with('Z') && text.parse::<jiff::Timestamp>().is_ok()
}
