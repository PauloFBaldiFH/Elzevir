// SPDX-License-Identifier: GPL-3.0-or-later
//! The resources of another catalog in the shape this catalog's export writes
//! (docs/specs/catalog/copy-cataloging.md, items 33 and 33b), after what the Library of
//! Congress converter writes (`marc2bibframe2`) and the plain forms of the ontology.

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};

use elzevir_data::{bibframe, vocabulary};
use elzevir_domain::catalog::IdentifierKind;

use super::super::read::concept_of;
use super::super::{BF, BFLC, MADSRDF, Node, Object, RDF, RDFS, literal};

/// How deep a resource described elsewhere in the document is read where it is cited.
const MAX_NESTING: usize = 8;
/// Most resources read in place in one record; the same one counts each time it is cited.
const MAX_RESOURCES: usize = 5_000;
/// Where the Library of Congress keeps its lists of codes.
const VOCABULARY: &str = "http://id.loc.gov/vocabulary/";
/// The relator codes.
const RELATORS: &str = "http://id.loc.gov/vocabulary/relators/";
/// The types of note, which a note of the converter has as a class.
const NOTE_TYPES: &str = "http://id.loc.gov/vocabulary/mnotetype/";

/// The values of the BIBFRAME property `name` of `node`.
pub(super) fn values<'a>(node: &'a Node, name: &'a str) -> impl Iterator<Item = &'a Object> {
    of(node, BF, name)
}

fn of<'a>(node: &'a Node, space: &'a str, name: &'a str) -> impl Iterator<Item = &'a Object> {
    node.properties
        .iter()
        .filter(move |(predicate, _)| predicate.strip_prefix(space) == Some(name))
        .map(|(_, object)| object)
}

/// Whether `node` has the BIBFRAME class `class`.
pub(super) fn is_a(node: &Node, class: &str) -> bool {
    node.types
        .iter()
        .any(|iri| iri.strip_prefix(BF) == Some(class))
}

/// Whether `role` is a relator code.
pub(super) fn is_relator(role: &str) -> bool {
    vocabulary::scheme("relators").is_some_and(|scheme| scheme.concept(role).is_some())
}

/// The text of a literal, whatever its language.
fn text(object: &Object) -> Option<&str> {
    match object {
        Object::Literal { text, .. } => Some(text.trim()).filter(|text| !text.is_empty()),
        _ => None,
    }
}

/// One text of the property: the one with no language tag, or else the first. The others
/// are the same thing in other scripts.
fn one_text<'a>(node: &'a Node, space: &'a str, name: &'a str) -> Option<&'a str> {
    of(node, space, name)
        .find(|object| matches!(object, Object::Literal { language: None, .. }))
        .and_then(text)
        .or_else(|| of(node, space, name).find_map(text))
}

fn boxed(node: Node) -> Object {
    Object::Node(Box::new(node))
}

/// The resources of a document, by their address.
pub(super) struct Document<'a> {
    named: BTreeMap<&'a str, &'a Node>,
    /// The addresses of the record itself, before any `#`.
    own: Vec<&'a str>,
    /// How many resources may still be read in place.
    left: Cell<usize>,
}

impl<'a> Document<'a> {
    pub(super) fn new(nodes: &'a [Node], own: [Option<&'a str>; 2]) -> Self {
        Self {
            named: nodes
                .iter()
                .filter_map(|node| Some((node.iri.as_deref()?, node)))
                .collect(),
            own: own
                .into_iter()
                .flatten()
                .map(|iri| iri.split_once('#').map_or(iri, |(before, _)| before))
                .collect(),
            left: Cell::new(MAX_RESOURCES),
        }
    }

    /// Whether `iri` is an address the source made for a part of the record.
    fn is_own(&self, iri: &str) -> bool {
        self.own.iter().any(|own| {
            iri.strip_prefix(own)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with(['#', '/']))
        })
    }

    /// `object` with the resources it cites in place, each with one BIBFRAME class and only
    /// what this catalog reads. `path` holds the addresses it is inside of.
    fn inline(&self, object: &Object, path: &mut Vec<&'a str>) -> Object {
        match object {
            Object::Iri(iri) => {
                let described = self
                    .named
                    .get_key_value(iri.as_str())
                    .filter(|_| !iri.starts_with(VOCABULARY) && concept_of(iri).is_none())
                    .filter(|_| path.len() < MAX_NESTING && !path.contains(&iri.as_str()));
                match described {
                    Some((iri, node)) => {
                        path.push(iri);
                        let node = self.simple(node, path);
                        path.pop();
                        boxed(node)
                    }
                    None => object.clone(),
                }
            }
            Object::Node(node) => boxed(self.simple(node, path)),
            Object::List(members) => Object::List(
                members
                    .iter()
                    .map(|member| match &member.iri {
                        Some(iri) => match self.inline(&Object::Iri(iri.clone()), path) {
                            Object::Node(node) => *node,
                            _ => member.clone(),
                        },
                        None => self.simple(member, path),
                    })
                    .collect(),
            ),
            Object::Literal { .. } => object.clone(),
        }
    }

    fn simple(&self, node: &Node, path: &mut Vec<&'a str>) -> Node {
        self.left.set(self.left.get().saturating_sub(1));
        let mut simple = Node {
            iri: None,
            types: types(node),
            properties: Vec::new(),
        };
        if self.left.get() == 0 {
            return simple;
        }
        let label = one_text(node, RDFS, "label")
            .or_else(|| one_text(node, MADSRDF, "authoritativeLabel"))
            .or_else(|| one_text(node, RDF, "value"));
        if let Some(label) = label {
            simple.label(label);
        }
        for iri in &node.types {
            let noted = iri
                .strip_prefix(NOTE_TYPES)
                .and_then(|code| vocabulary::scheme("mnotetype")?.concept(code));
            if let Some(kind) = noted {
                simple.text("noteType", kind.label);
            }
        }
        for (predicate, object) in &node.properties {
            let taken = predicate.starts_with(BF)
                || predicate.strip_prefix(RDF) == Some("value")
                || predicate.starts_with(BFLC)
                || matches!(
                    predicate.strip_prefix(MADSRDF),
                    Some(
                        "componentList"
                            | "elementList"
                            | "elementValue"
                            | "authoritativeLabel"
                            | "isIdentifiedByAuthority"
                    )
                );
            if taken {
                add(&mut simple, predicate, self.inline(object, path));
            }
        }
        simple
    }

    /// The resource `object` is, in place, with its own address.
    fn resource(&self, object: &Object) -> Option<(Node, Option<String>)> {
        let iri = match object {
            Object::Iri(iri) => Some(iri.clone()),
            Object::Node(node) => node.iri.clone(),
            _ => None,
        };
        match self.inline(object, &mut Vec::new()) {
            Object::Node(node) => Some((*node, iri)),
            _ => None,
        }
    }
}

/// Adds a value unless the same one is already there: the converter writes some twice.
fn add(node: &mut Node, predicate: &str, object: Object) {
    let pair = (predicate.to_owned(), object);
    if !node.properties.contains(&pair) {
        node.properties.push(pair);
    }
}

/// The BIBFRAME classes of `node` that no other of them is a kind of, with the classes of
/// MADS and the mark of an uncontrolled term. A resource with MADS classes alone gets the
/// BIBFRAME one that says the same.
fn types(node: &Node) -> Vec<String> {
    let classes: Vec<&str> = node
        .types
        .iter()
        .filter_map(|iri| iri.strip_prefix(BF))
        .collect();
    let mut types: Vec<String> = classes
        .iter()
        .filter(|class| {
            !classes
                .iter()
                .any(|other| other != *class && bibframe::is_a(other, class))
        })
        .map(|class| format!("{BF}{class}"))
        .collect();
    if types.is_empty() {
        let same = node.types.iter().find_map(|iri| {
            Some(match iri.strip_prefix(MADSRDF)? {
                "Topic" | "ComplexSubject" => "Topic",
                "Geographic" | "HierarchicalGeographic" => "Place",
                "PersonalName" => "Person",
                "CorporateName" => "Organization",
                "ConferenceName" => "Meeting",
                "FamilyName" => "Family",
                "Temporal" => "Temporal",
                "GenreForm" => "GenreForm",
                "Title" | "NameTitle" => "Hub",
                _ => return None,
            })
        });
        types.extend(same.map(|class| format!("{BF}{class}")));
    }
    let others = node
        .types
        .iter()
        .filter(|iri| iri.starts_with(MADSRDF) || iri.strip_prefix(BFLC) == Some("Uncontrolled"));
    types.extend(others.cloned());
    types
}

/// The Work and the Instance of a record, with what the model keeps apart from them.
#[derive(Default)]
pub(super) struct Shaped {
    pub(super) work: Node,
    pub(super) instance: Node,
    pub(super) classifications: Vec<Object>,
    /// The title of the Hub the Work is an expression of.
    pub(super) hub: Option<String>,
    /// `bflc:marcKey` of each agent and subject, by its label.
    pub(super) keys: BTreeMap<String, String>,
    pub(super) control: Option<(String, String)>,
    pub(super) says_its_rules: bool,
    pub(super) left_out: BTreeSet<String>,
    series: Option<(String, Option<String>)>,
    published: bool,
    statements_of_publication: Vec<Object>,
}

impl Shaped {
    /// `None` when the record cites more resources than one may.
    pub(super) fn of(
        document: &Document<'_>,
        work: Option<&Node>,
        instance: &Node,
    ) -> Option<Self> {
        let mut shaped = Self::default();
        if let Some(work) = work {
            shaped.work.types.clone_from(&work.types);
            for (name, object) in bibframe_properties(work) {
                shaped.of_work(document, name, object);
            }
        }
        shaped.instance.types.clone_from(&instance.types);
        for (name, object) in bibframe_properties(instance) {
            shaped.of_instance(document, name, object);
        }
        shaped.finish();
        (document.left.get() > 0).then_some(shaped)
    }

    fn finish(&mut self) {
        if let Some((title, number)) = self.series.take() {
            let series = number.map_or(title.clone(), |number| format!("{title} ; {number}"));
            self.instance.text("seriesStatement", &series);
        }
        // The same publication as text says nothing the activity did not.
        if !self.published {
            for object in std::mem::take(&mut self.statements_of_publication) {
                add(&mut self.instance, &bf("publicationStatement"), object);
            }
        }
    }

    fn of_work(&mut self, document: &Document<'_>, name: &str, object: &Object) {
        match name {
            "hasInstance" => {}
            "adminMetadata" => self.administration(document, object),
            "title" => title_into(&mut self.work, document, object),
            "classification" => self
                .classifications
                .push(document.inline(object, &mut Vec::new())),
            "expressionOf" => {
                let hub = document.resource(object).and_then(|(hub, _)| {
                    let titles = values(&hub, "title");
                    let title = titles.filter_map(|title| title.nodes().first());
                    title.filter_map(main_title).map(|(title, _)| title).next()
                });
                self.hub = self.hub.take().or(hub);
            }
            "contribution" => self.contribution(document, object),
            "subject" => self.subject(document, object, None),
            "genreForm" if concept(object).is_none() => {
                self.subject(document, object, Some("GenreForm"));
            }
            "summary" => labelled_into(&mut self.work, document, name, "Summary", object),
            "intendedAudience" if concept(object).is_none() => {
                labelled_into(&mut self.work, document, name, "IntendedAudience", object);
            }
            "tableOfContents" => {
                labelled_into(
                    &mut self.instance,
                    document,
                    name,
                    "TableOfContents",
                    object,
                );
            }
            "relation" | "hasSeries" if self.is_series(document, name, object) => {}
            _ => add(
                &mut self.work,
                &bf(name),
                document.inline(object, &mut Vec::new()),
            ),
        }
    }

    fn of_instance(&mut self, document: &Document<'_>, name: &str, object: &Object) {
        match name {
            "instanceOf" | "hasItem" => {}
            "adminMetadata" => self.administration(document, object),
            "title" => title_into(&mut self.instance, document, object),
            "provisionActivity" => self.provision(document, object),
            "publicationStatement" => self.statements_of_publication.push(object.clone()),
            "editionStatement" => match text(object) {
                Some(edition) if values(&self.instance, name).next().is_none() => {
                    self.instance.text(name, edition);
                }
                // The same edition in another script, or none.
                _ => {}
            },
            "seriesStatement" => {
                if let (Some(series), None) = (text(object), &self.series) {
                    self.series = Some((series.to_owned(), None));
                }
            }
            "seriesEnumeration" => {
                if let (Some(number), Some((_, held @ None))) = (text(object), &mut self.series) {
                    *held = Some(number.to_owned());
                }
            }
            "relation" | "hasSeries" if self.is_series(document, name, object) => {}
            "identifiedBy" => self.identifier(document, object),
            "extent" => {
                let Some((extent, _)) = document.resource(object) else {
                    self.left_out.insert(name.to_owned());
                    return;
                };
                if let Some(label) = one_text(&extent, RDFS, "label") {
                    self.instance.node(name, Node::labelled("Extent", label));
                }
                for note in values(&extent, "note") {
                    add(&mut self.instance, &bf("note"), note.clone());
                }
            }
            "tableOfContents" => {
                labelled_into(
                    &mut self.instance,
                    document,
                    name,
                    "TableOfContents",
                    object,
                );
            }
            _ => add(
                &mut self.instance,
                &bf(name),
                document.inline(object, &mut Vec::new()),
            ),
        }
    }

    /// The number of the record, its agency and its rules, from what the source says of the
    /// record itself.
    fn administration(&mut self, document: &Document<'_>, object: &Object) {
        let Some((about, _)) = document.resource(object) else {
            return;
        };
        self.says_its_rules |= values(&about, "descriptionConventions").next().is_some();
        if self.control.is_some() {
            return;
        }
        self.control = values(&about, "identifiedBy").find_map(|number| {
            let local = number.nodes().first().filter(|node| is_a(node, "Local"))?;
            let agency = values(local, "assigner").find_map(|assigner| match assigner {
                Object::Iri(iri) => iri.rsplit('/').next().map(str::to_uppercase),
                Object::Node(agency) => one_text(agency, BF, "code").map(str::to_owned),
                _ => None,
            })?;
            Some((agency, one_text(local, RDF, "value")?.to_owned()))
        });
    }

    /// Whether `object` ties the record to its series, which is then kept.
    fn is_series(&mut self, document: &Document<'_>, name: &str, object: &Object) -> bool {
        let Some((relation, _)) = document.resource(object) else {
            return false;
        };
        let series = if name == "hasSeries" {
            Some(relation.clone())
        } else {
            let says = |kind: &Object| match kind {
                Object::Iri(iri) => iri.ends_with("/relationship/series"),
                _ => false,
            };
            values(&relation, "relationship")
                .any(says)
                .then(|| values(&relation, "associatedResource").find_map(|of| of.nodes().first()))
                .flatten()
                .cloned()
        };
        let title = series.and_then(|series| {
            values(&series, "title")
                .filter_map(|title| title.nodes().first())
                .find_map(main_title)
                .map(|(title, _)| title)
                .or_else(|| one_text(&series, RDFS, "label").map(str::to_owned))
        });
        let Some(title) = title else {
            return false;
        };
        if self.series.is_none() {
            let number = one_text(&relation, BF, "seriesEnumeration").map(str::to_owned);
            self.series = Some((title, number));
        }
        true
    }

    fn contribution(&mut self, document: &Document<'_>, object: &Object) {
        let made = document.resource(object).and_then(|(contribution, _)| {
            // Read again from the citation, which still has the address of the agent.
            let (agent, iri) = Self::agent(document, object)?;
            let mut node = Node::blank(if is_a(&contribution, "PrimaryContribution") {
                "PrimaryContribution"
            } else {
                "Contribution"
            });
            node.node("agent", self.name(document, &agent, iri, "Person")?);
            for role in values(&contribution, "role") {
                match role {
                    Object::Iri(iri) if iri.starts_with(RELATORS) => {
                        node.add("role", role.clone());
                    }
                    Object::Node(role) => {
                        if let Some(label) = one_text(role, RDFS, "label") {
                            node.node("role", Node::labelled("Role", label));
                        }
                    }
                    _ => {}
                }
            }
            Some(node)
        });
        match made {
            Some(node) => add(&mut self.work, &bf("contribution"), boxed(node)),
            None => {
                self.left_out.insert("contribution".to_owned());
            }
        }
    }

    fn agent(document: &Document<'_>, contribution: &Object) -> Option<(Node, Option<String>)> {
        let of = |node: &Node| values(node, "agent").find_map(|agent| document.resource(agent));
        match contribution {
            Object::Node(node) => of(node),
            Object::Iri(iri) => of(document.named.get(iri.as_str())?),
            _ => None,
        }
    }

    /// The name of an agent or a subject, with its links: an address of an authority record,
    /// or of the thing itself. `kind` is its class when the source gives none this catalog
    /// tells apart.
    fn name(
        &mut self,
        document: &Document<'_>,
        found: &Node,
        iri: Option<String>,
        kind: &str,
    ) -> Option<Node> {
        let label = one_text(found, RDFS, "label")
            .map(str::to_owned)
            .or_else(|| {
                let titles = values(found, "title");
                let mut titles = titles.filter_map(|title| title.nodes().first());
                titles.find_map(main_title).map(|(title, _)| title)
            })?;
        let mut node = Node {
            iri: None,
            types: found.types.clone(),
            properties: Vec::new(),
        };
        // A Work as a subject is the title of one, as a Hub.
        for class in &mut node.types {
            if matches!(class.strip_prefix(BF), Some("Work")) {
                *class = bf("Hub");
            }
        }
        if !node
            .types
            .iter()
            .any(|class| class.strip_prefix(BF).is_some_and(|class| class != "Agent"))
        {
            node.types.retain(|class| !class.starts_with(BF));
            node.types.insert(0, bf(kind));
        }
        let components = of(found, MADSRDF, "componentList").find_map(|list| match list {
            Object::List(members) if members.len() > 1 => Some(members),
            _ => None,
        });
        let heading = components
            .and_then(|members| {
                let parts: Option<Vec<_>> = members
                    .iter()
                    .map(|member| one_text(member, MADSRDF, "authoritativeLabel"))
                    .collect();
                parts.map(|parts| parts.join(" -- "))
            })
            .unwrap_or(label);
        node.label(&heading);
        if let Some(key) = one_text(found, BFLC, "marcKey") {
            self.keys.insert(heading, key.to_owned());
        }
        for (predicate, object) in &found.properties {
            let is_list = matches!(
                predicate.strip_prefix(MADSRDF),
                Some("elementList" | "isIdentifiedByAuthority")
            ) || (components.is_some()
                && *predicate == format!("{MADSRDF}componentList"));
            if is_list {
                add(&mut node, predicate, object.clone());
            }
        }
        if let Some(iri) = iri.filter(|iri| iri.starts_with("http") && !document.is_own(iri)) {
            if iri.contains("/authorities/") {
                let authority = format!("{MADSRDF}isIdentifiedByAuthority");
                add(&mut node, &authority, Object::Iri(iri));
            } else {
                node.iri = Some(iri);
            }
        }
        Some(node)
    }

    fn subject(&mut self, document: &Document<'_>, object: &Object, kind: Option<&str>) {
        let made = document.resource(object).and_then(|(found, iri)| {
            // Without a source of its own, the address of the term says its list.
            let list = iri.as_deref().and_then(|iri| iri.rsplit_once('/'));
            let source = values(&found, "source")
                .find_map(source_code)
                .or_else(|| source_code(&Object::Iri(list?.0.to_owned())));
            let uncontrolled = found
                .types
                .iter()
                .any(|class| class.strip_prefix(BFLC) == Some("Uncontrolled"));
            let mut node = self.name(document, &found, iri, kind.unwrap_or("Topic"))?;
            if let Some(code) = source.filter(|_| !uncontrolled) {
                let mut source = Node::blank("Source");
                source.text("code", &code);
                node.node("source", source);
            }
            Some(node)
        });
        if let Some(node) = made {
            add(&mut self.work, &bf("subject"), boxed(node));
        } else {
            let name = kind.map_or("subject", |_| "genreForm");
            self.left_out.insert(name.to_owned());
        }
    }

    /// The publication as its place, publisher and date, and its coded date and countries
    /// apart. Production, distribution and manufacture get the same shape.
    fn provision(&mut self, document: &Document<'_>, object: &Object) {
        let Some((activity, _)) = document.resource(object) else {
            self.left_out.insert("provisionActivity".to_owned());
            return;
        };
        let class = activity
            .types
            .iter()
            .filter_map(|class| class.strip_prefix(BF))
            .find(|class| *class != "ProvisionActivity")
            .unwrap_or("Publication");
        let labels = |name: &'static str| {
            let nodes = values(&activity, name).flat_map(Object::nodes);
            let labels: Vec<_> = nodes
                .filter_map(|node| one_text(node, RDFS, "label"))
                .collect();
            (!labels.is_empty()).then(|| labels.join(if name == "place" { " ; " } else { " : " }))
        };
        let simple = |name: &'static str| one_text(&activity, BFLC, name).map(str::to_owned);
        let coded = values(&activity, "date").find_map(text);
        let place = simple("simplePlace").or_else(|| labels("place"));
        let agent = simple("simpleAgent").or_else(|| labels("agent"));
        let stated = simple("simpleDate");
        let date = stated.clone().or_else(|| coded.map(str::to_owned));

        let mut node = Node::blank(class);
        if let Some(place) = &place {
            node.node("place", Node::labelled("Place", place));
        }
        if let Some(agent) = &agent {
            node.node("agent", Node::labelled("Agent", agent));
        }
        if let Some(date) = &date {
            node.text("date", date);
        }
        let is_publication = class == "Publication";
        let repeated = is_publication && self.published;
        if !node.properties.is_empty() && !repeated {
            add(&mut self.instance, &bf("provisionActivity"), boxed(node));
            self.published |= is_publication;
        }
        let countries: Vec<_> = values(&activity, "place")
            .filter(|place| concept(place).is_some())
            .collect();
        if is_publication && !(countries.is_empty() && stated.is_none()) {
            let mut node = Node::blank(class);
            if let Some(date) = coded {
                node.text("date", date);
            }
            for country in countries {
                node.add("place", country.clone());
            }
            if !node.properties.is_empty() {
                add(&mut self.instance, &bf("provisionActivity"), boxed(node));
            }
        }
    }

    /// A number of the Instance: its class, value and qualifier. One that the source marks
    /// as cancelled or wrong is not a number of this Instance.
    fn identifier(&mut self, document: &Document<'_>, object: &Object) {
        let Some((number, _)) = document.resource(object) else {
            self.left_out.insert("identifiedBy".to_owned());
            return;
        };
        let refused = values(&number, "status").any(|status| match status {
            Object::Iri(iri) => iri.ends_with("/cancinv") || iri.ends_with("/incorrect"),
            _ => false,
        });
        if refused {
            return;
        }
        let class = number
            .types
            .iter()
            .filter_map(|class| class.strip_prefix(BF))
            .find(|class| {
                IdentifierKind::ALL
                    .iter()
                    .any(|kind| kind.bibframe_class() == *class)
            });
        let value = one_text(&number, RDF, "value").or_else(|| one_text(&number, RDFS, "label"));
        // A number that an agency gives, named by its source, is a statement.
        let (Some(class), Some(value), None) = (class, value, values(&number, "source").next())
        else {
            add(&mut self.instance, &bf("identifiedBy"), boxed(number));
            return;
        };
        let mut node = Node::blank(class);
        node.value(value);
        if let Some(qualifier) = one_text(&number, BF, "qualifier") {
            node.text("qualifier", qualifier);
        }
        add(&mut self.instance, &bf("identifiedBy"), boxed(node));
    }
}

fn bf(name: &str) -> String {
    format!("{BF}{name}")
}

fn bibframe_properties(node: &Node) -> impl Iterator<Item = (&str, &Object)> {
    node.properties
        .iter()
        .filter_map(|(predicate, object)| Some((predicate.strip_prefix(BF)?, object)))
}

/// `object` when it is a term of a list, by its address.
fn concept(object: &Object) -> Option<&str> {
    match object {
        Object::Iri(iri) if iri.starts_with(VOCABULARY) || concept_of(iri).is_some() => Some(iri),
        _ => None,
    }
}

/// Adds the label of `object` as a resource of `class` with nothing else.
fn labelled_into(
    node: &mut Node,
    document: &Document<'_>,
    name: &str,
    class: &str,
    object: &Object,
) {
    let label = match object {
        Object::Literal { .. } => text(object).map(str::to_owned),
        _ => document
            .resource(object)
            .and_then(|(found, _)| one_text(&found, RDFS, "label").map(str::to_owned)),
    };
    if let Some(label) = label {
        add(node, &bf(name), boxed(Node::labelled(class, &label)));
    }
}

/// Adds the title `object`: the title proper as one text, and any other as it is.
fn title_into(node: &mut Node, document: &Document<'_>, object: &Object) {
    let Some((title, _)) = document.resource(object) else {
        return;
    };
    let is_plain = title.types.iter().all(|class| *class == bf("Title"));
    match main_title(&title) {
        Some((text, count)) if is_plain => {
            let mut plain = Node::blank("Title");
            plain.text("mainTitle", &text);
            if let Some(count) = count {
                plain
                    .properties
                    .push((format!("{BFLC}nonSortNum"), literal(&count.to_string())));
            }
            // The converter names the title of a Work and that of its Instance apart.
            if values(node, "title").next().is_none() {
                node.node("title", plain);
            }
        }
        _ => add(node, &bf("title"), boxed(title)),
    }
}

/// The title with its parts and ` : ` before the subtitle, as the MARC mapping joins a
/// `245`, and how many of its characters do not count in its order.
fn main_title(title: &Node) -> Option<(String, Option<u8>)> {
    let main = one_text(title, BF, "mainTitle").or_else(|| one_text(title, RDFS, "label"))?;
    let mut text = main.to_owned();
    for part in ["partNumber", "partName"] {
        if let Some(part) = one_text(title, BF, part) {
            text.push(' ');
            text.push_str(part);
        }
    }
    if let Some(subtitle) = one_text(title, BF, "subtitle") {
        text.push_str(" : ");
        text.push_str(subtitle);
    }
    let count = one_text(title, BFLC, "nonSortNum")
        .and_then(|count| count.parse::<u8>().ok())
        .filter(|count| usize::from(*count) < main.chars().count());
    Some((text, count))
}

/// The code of the list a subject comes from.
fn source_code(source: &Object) -> Option<String> {
    match source {
        Object::Iri(iri) => match iri.strip_prefix("http://id.loc.gov/authorities/") {
            Some("subjects") => Some("lcsh".to_owned()),
            Some("childrensSubjects") => Some("lcac".to_owned()),
            Some("genreForms") => Some("lcgft".to_owned()),
            Some("names") => Some("naf".to_owned()),
            _ => iri
                .strip_prefix(VOCABULARY)
                .and_then(|rest| rest.rsplit('/').next())
                .map(str::to_owned),
        },
        Object::Node(source) => one_text(source, BF, "code")
            .or_else(|| one_text(source, RDFS, "label"))
            .map(str::to_owned),
        _ => None,
    }
}
