// SPDX-License-Identifier: GPL-3.0-or-later
//! A stored record as its Work and Instance (bibframe-completo.md, item 28a): the typed
//! columns as the Library of Congress MARC 21 to BIBFRAME conversion writes them, then the
//! classes and statements as they are stored.

use elzevir_data::vocabulary;
use elzevir_domain::catalog::{AgentKind, AuthorityLinkKind, NoteKind, SubjectKind};
use elzevir_domain::initial_articles::skipped;
use elzevir_domain::statement::{Description, EntityKind, EntityRef, Statement, Value};

use super::deposit::deposit_nodes;
use super::items::{HeldItem, item_node};
use super::mads::{describe_subject, name_elements};
use super::{BF, BFLC, IriBase, MADSRDF, Node, Object, RDF, literal};
use crate::catalog::{AuthorityLink, HubLink, NewContribution, NewRecord, NewSubject};
use crate::covers::CoverId;
use crate::export::{ExportedDeposit, InstanceLinks, StoredRecord};
use crate::listing::hub_nonsort;
use crate::relators::{self, Abbreviated};

/// The Work, the Instance and the Items of `stored`, in that order. The Items are `items`,
/// read by name (item 28b), not the edge-coded ones of `stored`; the Instance's covers are
/// `covers`, main cover first (covers.md, item 13); a published `deposit` adds its
/// `bf:Item` and digital collections after the Items (deposit.md, stage 5, items 23 to 25);
/// `links` adds `bf:partOf` and `bf:hasPart` to the Instances of this catalog it is linked
/// to (parts-and-host.md, item 18).
#[must_use]
pub fn record_graph(
    stored: &StoredRecord,
    items: &[HeldItem],
    covers: &[CoverId],
    deposit: Option<&ExportedDeposit>,
    links: &InstanceLinks,
    base: &IriBase,
) -> Vec<Node> {
    let work_iri = base.entity(entity(EntityKind::Work, stored.work.0));
    let instance_iri = base.entity(entity(EntityKind::Instance, stored.instance.0));
    let mut work = work_node(&stored.record, base);
    work.iri = Some(work_iri.clone());
    work.add("hasInstance", Object::Iri(instance_iri.clone()));
    let mut instance = instance_node(&stored.record, base);
    instance.add("instanceOf", Object::Iri(work_iri));
    for contribution in &stored.edition_contributions {
        instance.node("contribution", contribution_node(contribution));
    }
    // Beside the publication in the words of the book (authorities.md, item 104).
    for place in &stored.edition_places {
        let mut publication = Node::blank("Publication");
        publication.node("place", subject_node(place));
        instance.node("provisionActivity", publication);
    }
    for cover in covers {
        instance.node("coverArt", cover_node(*cover, base));
    }
    for host in &links.hosts {
        instance.add(
            "partOf",
            Object::Iri(base.entity(entity(EntityKind::Instance, host.0))),
        );
    }
    for part in &links.parts {
        instance.add(
            "hasPart",
            Object::Iri(base.entity(entity(EntityKind::Instance, part.0))),
        );
    }
    let items = items
        .iter()
        .map(|item| item_node(item, &instance_iri, base))
        .collect::<Vec<_>>();
    for item in &items {
        if let Some(iri) = &item.iri {
            instance.add("hasItem", Object::Iri(iri.clone()));
        }
    }
    let deposit = deposit
        .map(|deposit| deposit_nodes(deposit, &mut instance, &instance_iri, base))
        .unwrap_or_default();
    instance.iri = Some(instance_iri);
    let mut nodes = vec![work, instance];
    nodes.extend(items);
    nodes.extend(deposit);
    nodes
}

/// A cover as a named `bf:CoverArt`, with the address of its image when the export knows
/// the server's.
fn cover_node(cover: CoverId, base: &IriBase) -> Node {
    let mut node = Node::blank("CoverArt");
    node.iri = Some(base.cover(cover));
    if let Some(image) = base.cover_image(cover) {
        node.add("electronicLocator", Object::Iri(image));
    }
    node
}

const fn entity(entity: EntityKind, id: i64) -> EntityRef {
    EntityRef { entity, id }
}

fn work_node(record: &NewRecord, base: &IriBase) -> Node {
    let mut work = described("Work", &record.work_description);
    let titled = |text: &str, said| title(text, said, &record.languages);
    work.node(
        "title",
        titled(&record.work_title, record.instance.nonsort.work),
    );
    match &record.hub {
        Some(HubLink::Stored(hub)) => work.add(
            "expressionOf",
            Object::Iri(base.entity(entity(EntityKind::Hub, hub.0))),
        ),
        // A Hub not stored yet is described in place, by its title.
        Some(HubLink::Titled(hub_title)) => {
            let mut hub = described("Hub", &Description::default());
            let said = hub_nonsort(
                hub_title,
                record.instance.nonsort.hub,
                &record.work_title,
                &record.languages,
            );
            hub.node("title", title::<&str>(hub_title, said, &[]));
            work.node("expressionOf", hub);
        }
        None => {}
    }
    for contribution in &record.contributions {
        work.node("contribution", contribution_node(contribution));
    }
    for subject in &record.subjects {
        work.node("subject", subject_node(subject));
    }
    for language in &record.languages {
        work.add("language", concept("languages", language));
    }
    if let Some(number) = &record.classification {
        work.node(
            "classification",
            classification(number, record.classification_scheme.as_deref()),
        );
    }
    if let Some(summary) = &record.summary {
        work.node("summary", Node::labelled("Summary", summary));
    }
    if let Some(audience) = &record.audience {
        work.node(
            "intendedAudience",
            Node::labelled("IntendedAudience", audience),
        );
    }
    for relation in &record.relations {
        work.add(
            relation.kind.bibframe_property(),
            Object::Iri(base.entity(entity(EntityKind::Work, relation.work.0))),
        );
    }
    statements(&mut work, &record.work_description.statements, base);
    work
}

fn instance_node(record: &NewRecord, base: &IriBase) -> Node {
    let data = &record.instance;
    let mut instance = described("Instance", &data.description);
    instance.node(
        "title",
        title(
            &data.title,
            record.instance.nonsort.instance,
            &record.languages,
        ),
    );
    if let Some(edition) = &data.edition {
        instance.text("editionStatement", edition);
    }
    if data.place.is_some() || data.publisher.is_some() || data.date.is_some() {
        let mut publication = Node::blank("Publication");
        if let Some(place) = &data.place {
            publication.node("place", Node::labelled("Place", place));
        }
        if let Some(publisher) = &data.publisher {
            publication.node("agent", Node::labelled("Agent", publisher));
        }
        if let Some(date) = &data.date {
            publication.text("date", date);
        }
        instance.node("provisionActivity", publication);
    }
    if let Some(extent) = &data.extent {
        instance.node("extent", Node::labelled("Extent", extent));
    }
    if let Some(series) = &data.series {
        instance.text("seriesStatement", series);
    }
    for identifier in &data.identifiers {
        let mut node = Node::blank(identifier.kind.bibframe_class());
        node.value(&identifier.value);
        if let Some(qualifier) = &identifier.qualifier {
            node.text("qualifier", qualifier);
        }
        instance.node("identifiedBy", node);
    }
    for note in data.notes.iter().filter(|note| note.is_public()) {
        match note.kind {
            NoteKind::Contents => {
                instance.node(
                    "tableOfContents",
                    Node::labelled("TableOfContents", &note.text),
                );
            }
            NoteKind::General => instance.node("note", Node::labelled("Note", &note.text)),
            NoteKind::Local => {
                let mut local = Node::labelled("Note", &note.text);
                local.text("noteType", "local");
                instance.node("note", local);
            }
        }
    }
    statements(&mut instance, &data.description.statements, base);
    instance
}

/// A node of `entity` and of each of its classes, without statements yet.
fn described(entity: &str, description: &Description) -> Node {
    let mut node = Node::blank(entity);
    node.types.extend(
        description
            .classes
            .iter()
            .map(|class| format!("{BF}{class}")),
    );
    node
}

/// The title, with the characters that do not count in its order when there are some, or
/// when somebody said there are none (title-order.md, item 14).
fn title<L: AsRef<str>>(main: &str, said: Option<u8>, languages: &[L]) -> Node {
    let mut title = Node::blank("Title");
    title.text("mainTitle", main);
    if let Some(count) = skipped(main, said, languages).or(said.filter(|count| *count == 0)) {
        title
            .properties
            .push((format!("{BFLC}nonSortNum"), literal(&count.to_string())));
    }
    title
}

fn contribution_node(contribution: &NewContribution) -> Node {
    let mut node = Node::blank(if contribution.primary {
        "PrimaryContribution"
    } else {
        "Contribution"
    });
    let mut agent = linked(
        agent_class(contribution.kind),
        &contribution.heading,
        &contribution.identifiers,
    );
    if let Some(elements) = name_elements(
        contribution.kind,
        &contribution.heading,
        &contribution.name_parts,
    ) {
        agent.add_mads("elementList", elements);
    }
    node.add("agent", Object::Node(Box::new(agent)));
    if let Some(role) = &contribution.role {
        let term = relators::term_alone(Some(role), contribution.role_term.as_deref());
        node.add("role", role_object(role, term));
    }
    if let Some(term) = &contribution.role_term {
        node.node("role", Node::labelled("Role", term));
    }
    node
}

/// A relator code is a concept of the `relators` list, and so is what an abbreviated `term`
/// means there; any other role is a term.
fn role_object(role: &str, term: Option<&str>) -> Object {
    let role = match term.and_then(relators::abbreviated) {
        Some(Abbreviated::Code(code)) => code,
        Some(Abbreviated::Word(word)) => {
            return Object::Node(Box::new(Node::labelled("Role", word)));
        }
        None => role,
    };
    vocabulary::scheme("relators")
        .filter(|scheme| scheme.concept(role).is_some())
        .map_or_else(
            || Object::Node(Box::new(Node::labelled("Role", role))),
            |scheme| Object::Iri(scheme.concept_iri(role)),
        )
}

fn subject_node(subject: &NewSubject) -> Node {
    let mut node = linked(
        subject_class(subject.kind),
        &subject.heading,
        &subject.identifiers,
    );
    describe_subject(subject, &mut node);
    // An uncontrolled term is also `bflc:Uncontrolled`, as LC writes a `653`, and names
    // no source (local-subjects.md, item 11).
    if subject.uncontrolled {
        node.types.push(format!("{BFLC}Uncontrolled"));
    }
    if let Some(thesaurus) = subject.thesaurus.as_ref().filter(|_| !subject.uncontrolled) {
        let mut source = Node::blank("Source");
        source.text("code", thesaurus);
        node.node("source", source);
    }
    node
}

/// A named entity with its links: the first link to the thing itself names the node
/// (MARC21 `$1`), a link to an authority record is `madsrdf:isIdentifiedByAuthority`
/// (`$0` as an IRI), and a control number is an identifier (`$0` as a number).
fn linked(class: &str, label: &str, links: &[AuthorityLink]) -> Node {
    let mut node = Node::labelled(class, label);
    for link in links {
        let is_iri = link.value.starts_with("http://") || link.value.starts_with("https://");
        match link.kind {
            AuthorityLinkKind::RealWorldObject if is_iri && node.iri.is_none() => {
                node.iri = Some(link.value.clone());
            }
            AuthorityLinkKind::AuthorityRecord if is_iri => node.properties.push((
                format!("{MADSRDF}isIdentifiedByAuthority"),
                Object::Iri(link.value.clone()),
            )),
            // Another IRI of the thing itself is the value of an identifier as an IRI,
            // so it reads back as a link to the thing and not to an authority record.
            AuthorityLinkKind::RealWorldObject if is_iri => {
                let mut identifier = Node::blank("Identifier");
                identifier
                    .properties
                    .push((format!("{RDF}value"), Object::Iri(link.value.clone())));
                node.node("identifiedBy", identifier);
            }
            AuthorityLinkKind::AuthorityRecord | AuthorityLinkKind::RealWorldObject => {
                let mut identifier = Node::blank("Identifier");
                identifier.value(&link.value);
                node.node("identifiedBy", identifier);
            }
        }
    }
    node
}

fn classification(number: &str, scheme: Option<&str>) -> Node {
    let class = match scheme {
        Some("ddc") => "ClassificationDdc",
        Some("lcc") => "ClassificationLcc",
        Some("udc") => "ClassificationUdc",
        Some("nlm") => "ClassificationNlm",
        _ => "Classification",
    };
    let mut node = Node::blank(class);
    node.text("classificationPortion", number);
    if let (Some(code), "Classification") = (scheme, class) {
        let mut source = Node::blank("Source");
        source.text("code", code);
        node.node("source", source);
    }
    node
}

/// The concept `code` of `scheme`, by its IRI.
fn concept(scheme: &str, code: &str) -> Object {
    Object::Iri(vocabulary::scheme(scheme).map_or_else(
        || format!("http://id.loc.gov/vocabulary/{scheme}/{code}"),
        |scheme| scheme.concept_iri(code),
    ))
}

/// The stored statements of a resource, after what its columns gave.
pub(super) fn statements(node: &mut Node, statements: &[Statement], base: &IriBase) {
    for statement in statements {
        let object = value_object(&statement.value, base);
        node.add(&statement.property, object);
    }
}

fn value_object(value: &Value, base: &IriBase) -> Object {
    match value {
        Value::Literal { text, language } => Object::Literal {
            text: text.clone(),
            language: language.clone(),
        },
        Value::Concept { scheme, code } => concept(scheme, code),
        Value::Entity(reference) => Object::Iri(base.entity(*reference)),
        Value::Iri(iri) => Object::Iri(iri.clone()),
        Value::Resource(resource) => {
            let mut node = Node::blank(&resource.class);
            if let Some(label) = &resource.label {
                node.label(label);
            }
            statements(&mut node, &resource.statements, base);
            Object::Node(Box::new(node))
        }
    }
}

const fn agent_class(kind: AgentKind) -> &'static str {
    match kind {
        AgentKind::Person => "Person",
        AgentKind::Organization => "Organization",
        AgentKind::Meeting => "Meeting",
        AgentKind::Family => "Family",
    }
}

const fn subject_class(kind: SubjectKind) -> &'static str {
    match kind {
        SubjectKind::Topic => "Topic",
        SubjectKind::Place => "Place",
        SubjectKind::Person => "Person",
        SubjectKind::Title => "Hub",
        SubjectKind::GenreForm => "GenreForm",
        SubjectKind::Temporal => "Temporal",
        SubjectKind::Organization => "Organization",
        SubjectKind::Meeting => "Meeting",
        SubjectKind::Family => "Family",
    }
}

/// The `bf:` classes and properties of `nodes` that the ontology does not have, in the
/// order met; empty when the graph uses only the ontology's terms.
#[must_use]
pub fn foreign_terms(nodes: &[Node]) -> Vec<String> {
    fn walk(node: &Node, found: &mut Vec<String>) {
        let local = |iri: &str| iri.strip_prefix(BF).map(str::to_owned);
        for class in node.types.iter().filter_map(|iri| local(iri)) {
            if elzevir_data::bibframe::class(&class).is_none() {
                found.push(class);
            }
        }
        for (predicate, object) in &node.properties {
            if let Some(name) = local(predicate)
                && elzevir_data::bibframe::property(&name).is_none()
            {
                found.push(name);
            }
            for inner in object.nodes() {
                walk(inner, found);
            }
        }
    }
    let mut found = Vec::new();
    for node in nodes {
        walk(node, &mut found);
    }
    found
}

#[cfg(test)]
pub(super) mod tests {
    use elzevir_domain::catalog::{
        BranchId, HubId, IdentifierKind, InstanceId, ItemId, WorkId, WorkRelationKind,
    };
    use elzevir_domain::statement::Resource;

    use super::*;
    use crate::catalog::{
        ItemStatus, NamePart, NewIdentifier, NewInstance, NewNote, NewWorkRelation,
    };
    use crate::description::printed_book;
    use crate::rdf::write_turtle;
    use elzevir_domain::catalog::NamePartKind;

    fn contributions() -> Vec<NewContribution> {
        let link = |kind, value: &str| AuthorityLink {
            kind,
            value: value.to_owned(),
        };
        vec![
            NewContribution {
                kind: AgentKind::Person,
                heading: "Assis, Machado de, 1839-1908".to_owned(),
                role: Some("aut".to_owned()),
                role_term: Some("autor".to_owned()),
                primary: true,
                name_parts: vec![NamePart {
                    kind: NamePartKind::Date,
                    start: 19,
                }],
                identifiers: vec![
                    link(
                        AuthorityLinkKind::RealWorldObject,
                        "http://viaf.org/viaf/2467372",
                    ),
                    link(
                        AuthorityLinkKind::RealWorldObject,
                        "http://www.wikidata.org/entity/Q311145",
                    ),
                    link(
                        AuthorityLinkKind::AuthorityRecord,
                        "http://id.loc.gov/authorities/names/n79029745",
                    ),
                ],
                authority: None,
            },
            NewContribution {
                kind: AgentKind::Organization,
                heading: "Editora \"Garnier\"".to_owned(),
                role: Some("ilustrador".to_owned()),
                role_term: None,
                primary: false,
                name_parts: Vec::new(),
                identifiers: vec![link(AuthorityLinkKind::AuthorityRecord, "(BR)123")],
                authority: None,
            },
        ]
    }

    pub(in crate::rdf) fn items() -> Vec<HeldItem> {
        let shelved = HeldItem {
            id: ItemId(11),
            barcode: Some("000123".to_owned()),
            inventory_number: Some("T1".to_owned()),
            branch: BranchId(1),
            branch_name: "Biblioteca Central".to_owned(),
            policy: Some("Empréstimo normal".to_owned()),
            call_number: Some("869.3 A848d".to_owned()),
            sublocation: Some("Estantes gerais".to_owned()),
            collection: Some("Literatura".to_owned()),
            copy_number: Some("ex. 1".to_owned()),
            issue_statement: None,
            enumeration: Some("v. 12".into()),
            chronology: Some("2020".into()),
            acquired_on: Some("2020-03-01".to_owned()),
            came_from: Some("Livraria Fictícia".to_owned()),
            source: Some(elzevir_domain::acquisitions::gift::ItemSource::Gift),
            status: ItemStatus::default(),
            description: Description::default(),
            kept: Vec::new(),
        };
        let lost = HeldItem {
            id: ItemId(12),
            barcode: None,
            inventory_number: None,
            call_number: None,
            sublocation: None,
            collection: None,
            copy_number: None,
            acquired_on: None,
            came_from: None,
            source: None,
            status: ItemStatus {
                lost: 1,
                restricted: 2,
                ..ItemStatus::default()
            },
            ..shelved.clone()
        };
        vec![shelved, lost]
    }

    pub(in crate::rdf) fn record() -> StoredRecord {
        let (mut work, mut instance) = printed_book();
        work.statements.push(Statement {
            property: "genreForm".to_owned(),
            value: Value::Resource(Resource {
                class: "GenreForm".to_owned(),
                label: Some("Romances".to_owned()),
                statements: Vec::new(),
            }),
        });
        work.statements.push(Statement {
            property: "genreForm".to_owned(),
            value: Value::Iri("http://id.loc.gov/authorities/genreForms/gf2015026020".to_owned()),
        });
        instance.statements.push(Statement {
            property: "dimensions".to_owned(),
            value: Value::Literal {
                text: "21 cm".to_owned(),
                language: None,
            },
        });
        StoredRecord {
            instance: InstanceId(7),
            work: WorkId(3),
            record: NewRecord {
                work_title: "Dom Casmurro".to_owned(),
                work_description: work,
                hub: Some(HubLink::Stored(HubId(2))),
                relations: vec![NewWorkRelation {
                    kind: WorkRelationKind::AdaptationOf,
                    work: WorkId(1),
                }],
                classification: Some("869.3".to_owned()),
                classification_scheme: Some("ddc".to_owned()),
                summary: Some("Bentinho recorda Capitu.".to_owned()),
                audience: Some("Ensino médio.".to_owned()),
                languages: vec!["por".to_owned()],
                contributions: contributions(),
                subjects: vec![NewSubject {
                    kind: SubjectKind::Topic,
                    heading: "Ciúme -- Ficção".to_owned(),
                    thesaurus: Some("larpcal".to_owned()),
                    uncontrolled: false,
                    subdivisions: vec![SubjectKind::GenreForm],
                    name_parts: Vec::new(),
                    identifiers: Vec::new(),
                    authority: None,
                }],
                instance: NewInstance {
                    origin: None,
                    reviewed: None,
                    import: None,
                    original: None,
                    title: "Dom Casmurro".to_owned(),
                    nonsort: crate::catalog::TitleCounts::default(),
                    description: instance,
                    edition: Some("2. ed.".to_owned()),
                    place: Some("Rio de Janeiro".to_owned()),
                    publisher: Some("Garnier".to_owned()),
                    date: Some("1899".to_owned()),
                    extent: Some("195 p.".to_owned()),
                    series: Some("Clássicos".to_owned()),
                    identifiers: vec![NewIdentifier {
                        kind: IdentifierKind::Isbn,
                        value: "9788535910667".to_owned(),
                        qualifier: Some("(broch.)".to_owned()),
                    }],
                    notes: vec![
                        NewNote {
                            visibility: None,
                            kind: NoteKind::Contents,
                            text: "Cap. 1 -- Cap. 2.".to_owned(),
                        },
                        NewNote {
                            visibility: Some(crate::catalog::NoteVisibility::Public),
                            kind: NoteKind::Local,
                            text: "Doação.".to_owned(),
                        },
                    ],
                    opac_hidden: false,
                },
                items: crate::catalog::RecordItems::default(),
                source: None,
            },
            edition_contributions: Vec::new(),
            edition_places: Vec::new(),
        }
    }

    /// A published deposit with a primary PDF, one supplement and two digital collections.
    pub(in crate::rdf) fn deposit() -> ExportedDeposit {
        use crate::export::ExportedFile;
        use crate::repository::{DepositId, DigitalCollectionId, FileId};
        ExportedDeposit {
            id: DepositId(0xab),
            licence: Some(crate::repository::Licence::CcBy),
            primary: Some(ExportedFile {
                file: FileId(1),
                seq: 2,
                label: "Full text".to_owned(),
                media_type: "application/pdf".to_owned(),
                bytes: 52_431,
            }),
            supplements: vec![ExportedFile {
                file: FileId(2),
                seq: 1,
                label: "Data tables".to_owned(),
                media_type: "text/csv".to_owned(),
                bytes: 812,
            }],
            collections: vec![
                (DigitalCollectionId(7), "Local history".to_owned()),
                (DigitalCollectionId(9), "Theses".to_owned()),
            ],
        }
    }

    #[test]
    fn a_deposit_is_an_item_of_the_instance_in_its_digital_collections() {
        // deposit.md, stage 5, items 24 and 25.
        let graph = record_graph(
            &record(),
            &[],
            &[],
            Some(&deposit()),
            &InstanceLinks::default(),
            &IriBase::new("https://biblioteca.example/bf/")
                .with_server("https://biblioteca.example"),
        );
        assert_eq!(foreign_terms(&graph), Vec::<String>::new());
        insta::assert_snapshot!(write_turtle(&graph));
    }

    #[test]
    fn without_the_server_s_address_a_deposit_keeps_its_iri_but_no_locators() {
        let graph = record_graph(
            &record(),
            &[],
            &[],
            Some(&deposit()),
            &InstanceLinks::default(),
            &IriBase::new("https://biblioteca.example/bf/"),
        );
        let text = write_turtle(&graph);
        assert!(
            text.contains(
                "<https://biblioteca.example/bf/deposits/000000000000000000000000000000ab>"
            )
        );
        assert!(!text.contains("electronicLocator"), "{text}");
    }

    #[test]
    fn a_record_uses_only_the_ontology_s_classes_and_properties() {
        let graph = record_graph(
            &record(),
            &items(),
            &[CoverId(4), CoverId(2)],
            None,
            &InstanceLinks::default(),
            &IriBase::new("https://biblioteca.example/bf/")
                .with_server("https://biblioteca.example"),
        );
        assert_eq!(foreign_terms(&graph), Vec::<String>::new());
    }

    #[test]
    fn an_instance_names_the_instances_it_is_part_of_and_its_parts() {
        // parts-and-host.md, item 18.
        let graph = record_graph(
            &record(),
            &[],
            &[],
            None,
            &InstanceLinks {
                hosts: vec![InstanceId(90)],
                parts: vec![InstanceId(91), InstanceId(92)],
            },
            &IriBase::new("https://biblioteca.example/bf/"),
        );
        assert_eq!(foreign_terms(&graph), Vec::<String>::new());
        let text = write_turtle(&graph);
        for expected in [
            "bf:partOf <https://biblioteca.example/bf/instances/90>",
            "bf:hasPart <https://biblioteca.example/bf/instances/91>",
            "bf:hasPart <https://biblioteca.example/bf/instances/92>",
        ] {
            assert!(text.contains(expected), "{expected} in {text}");
        }
    }

    #[test]
    fn a_kit_names_the_items_kept_in_it() {
        // docs/specs/circulation/kits.md, item 22.
        let mut kit = items();
        kit.truncate(1);
        kit[0].kept = vec![ItemId(12), ItemId(13)];
        let base = IriBase::new("https://biblioteca.example/bf/");
        let links = InstanceLinks::default();
        let text = write_turtle(&record_graph(&record(), &kit, &[], None, &links, &base));
        for kept in [12, 13] {
            let expected = format!("bf:hasPart <https://biblioteca.example/bf/items/{kept}>");
            assert!(text.contains(&expected), "{expected} in {text}");
        }
    }

    #[test]
    fn a_record_is_written_as_turtle() {
        let graph = record_graph(
            &record(),
            &items(),
            &[CoverId(4), CoverId(2)],
            None,
            &InstanceLinks::default(),
            &IriBase::new("https://biblioteca.example/bf/")
                .with_server("https://biblioteca.example"),
        );
        insta::assert_snapshot!(write_turtle(&graph));
    }

    #[test]
    fn a_record_is_written_as_rdf_xml() {
        let graph = record_graph(
            &record(),
            &items(),
            &[CoverId(4), CoverId(2)],
            None,
            &InstanceLinks::default(),
            &IriBase::new("https://biblioteca.example/bf/")
                .with_server("https://biblioteca.example"),
        );
        insta::assert_snapshot!(crate::rdf::write_rdf_xml(&graph));
    }
}
