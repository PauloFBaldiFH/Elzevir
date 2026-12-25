// SPDX-License-Identifier: GPL-3.0-or-later
//! A record of another catalog read at its own address
//! (docs/specs/catalog/copy-cataloging.md, items 34 to 34d).

use crate::drafts::Draft;
use crate::rdf::{Elsewhere, Node, elsewhere, foreign_nodes, is_instance};
use crate::received_record::ReceivedRecord;
use crate::source_search::NoAnswer;

/// Most characters of an address.
const MOST_CHARS: usize = 2_000;

/// Most Instances of a Work that are asked for, when the address is the Work's.
pub const MOST_INSTANCES: usize = 3;

/// The address of a record, checked: `http` or `https`, with a host and without a login.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordAddress(String);

/// Why a text is not the address of a record.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum AddressProblem {
    /// Not an `http` or `https` address, or a longer one than any catalog gives.
    #[error("not an http or https address")]
    NotAnAddress,
    /// It has a login before the host, which would be stored and shown with it.
    #[error("the address has a login in it")]
    Login,
}

impl RecordAddress {
    /// The address `typed` is.
    ///
    /// # Errors
    ///
    /// [`AddressProblem`] when it is none, or has a login.
    pub fn new(typed: &str) -> Result<Self, AddressProblem> {
        let address = Self(typed.trim().to_owned());
        let is_text = |c: char| !c.is_whitespace() && !c.is_control();
        if address.authority().contains('@') {
            return Err(AddressProblem::Login);
        }
        let fits = address.0.chars().count() <= MOST_CHARS && address.0.chars().all(is_text);
        if address.host().is_empty() || !fits {
            return Err(AddressProblem::NotAnAddress);
        }
        Ok(address)
    }

    /// The address, as typed.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The host, without its port: what the record's origin says.
    #[must_use]
    pub fn host(&self) -> &str {
        let authority = self.authority();
        if authority.starts_with('[') {
            // An IPv6 address, whose colons are its own.
            return authority.split_inclusive(']').next().unwrap_or_default();
        }
        authority.split(':').next().unwrap_or_default()
    }

    /// The host with its port and its login; empty when the scheme is another one.
    fn authority(&self) -> &str {
        let rest = ["https://", "http://"].into_iter().find_map(|scheme| {
            let start = self.0.get(..scheme.len())?;
            let rest = self.0.get(scheme.len()..)?;
            start.eq_ignore_ascii_case(scheme).then_some(rest)
        });
        rest.and_then(|rest| rest.split(['/', '?', '#', '\\']).next())
            .unwrap_or_default()
    }

    /// Whether `other` is an address of the same host.
    #[must_use]
    pub fn shares_host(&self, other: &Self) -> bool {
        self.host().eq_ignore_ascii_case(other.host())
    }

    /// Where a record read here says it came from.
    #[must_use]
    pub fn origin(&self) -> String {
        format!("address:{}", self.host().to_lowercase())
    }
}

/// What was found at an address.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AtAddress {
    /// The records, more than one when the address is of a Work with several Instances.
    Found(Vec<Draft>),
    /// Nothing usable in time.
    NoResponse(NoAnswer),
    /// The site answered with this HTTP status and no record.
    Status(u16),
    /// What the site sent describes no book in a form this catalog reads.
    NoRecord,
}

/// A document that describes the record only in part, and where the rest of it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RdfPart {
    nodes: Vec<Node>,
    document: Vec<u8>,
    /// What is still to be asked for, all of it on the host of the record.
    pub rest: Rest,
}

/// What an RDF document leaves to be read at another address.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Rest {
    /// Nothing: it describes the Instance and its Work, or cites no address of the rest.
    Nothing,
    /// The Work of its Instance.
    Work(RecordAddress),
    /// The Instances of its Work, at most [`MOST_INSTANCES`].
    Instances(Vec<RecordAddress>),
}

impl RdfPart {
    /// What `document`, in RDF/XML or Turtle, read at `address` says; `None` when it is not
    /// RDF.
    #[must_use]
    pub fn read(address: &RecordAddress, document: Vec<u8>) -> Option<Self> {
        let nodes = foreign_nodes(&document)?;
        let near = |cited: String| {
            RecordAddress::new(&cited)
                .ok()
                .filter(|cited| cited.shares_host(address) && cited != address)
        };
        let rest = match elsewhere(&nodes) {
            Elsewhere::Nothing => Rest::Nothing,
            Elsewhere::Work(work) => near(work).map_or(Rest::Nothing, Rest::Work),
            Elsewhere::Instances(instances) => {
                let near: Vec<_> = instances
                    .into_iter()
                    .filter_map(near)
                    .take(MOST_INSTANCES)
                    .collect();
                if near.is_empty() {
                    Rest::Nothing
                } else {
                    Rest::Instances(near)
                }
            }
        };
        Some(Self {
            nodes,
            document,
            rest,
        })
    }

    /// The record of this Instance, with what `work` says of the resources both describe.
    /// The document kept with it is the one of the Instance, which cites the other.
    #[must_use]
    pub fn record(self, work: Option<&Self>) -> Option<ReceivedRecord> {
        let mut nodes = self.nodes;
        if let Some(work) = work {
            let fuller = |iri: &Option<String>| {
                iri.is_some() && work.nodes.iter().any(|node| node.iri == *iri)
            };
            nodes.retain(|node| is_instance(node) || !fuller(&node.iri));
            let known: Vec<_> = nodes.iter().filter_map(|node| node.iri.clone()).collect();
            let new = |node: &&Node| node.iri.as_ref().is_none_or(|iri| !known.contains(iri));
            nodes.extend(work.nodes.iter().filter(new).cloned());
        }
        ReceivedRecord::described(&nodes, self.document)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SITE: &str = "https://catalog.example.org/instances/7";

    /// An RDF/XML document of `resources`.
    fn document(resources: &str) -> Vec<u8> {
        format!(
            "<rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\" \
             xmlns:rdfs=\"http://www.w3.org/2000/01/rdf-schema#\" \
             xmlns:bf=\"http://id.loc.gov/ontologies/bibframe/\">{resources}</rdf:RDF>"
        )
        .into_bytes()
    }

    fn part(resources: &str) -> RdfPart {
        let site = RecordAddress::new(SITE).unwrap();
        RdfPart::read(&site, document(resources)).unwrap()
    }

    fn at(path: &str) -> RecordAddress {
        RecordAddress::new(&format!("https://catalog.example.org/{path}")).unwrap()
    }

    fn title(text: &str) -> String {
        format!("<bf:title><bf:Title><bf:mainTitle>{text}</bf:mainTitle></bf:Title></bf:title>")
    }

    #[test]
    fn an_address_has_a_host_and_no_login() {
        let read = |typed: &str| RecordAddress::new(typed).map(|a| a.host().to_owned());
        assert_eq!(read(SITE).unwrap(), "catalog.example.org");
        assert_eq!(
            read(" HTTP://Example.org:8080?id=1 ").unwrap(),
            "Example.org"
        );
        assert_eq!(read("http://[2001:db8::1]:80/a").unwrap(), "[2001:db8::1]");
        for wrong in ["", "7", "ftp://example.org/a", "https://", "https:///a"] {
            assert_eq!(read(wrong), Err(AddressProblem::NotAnAddress), "{wrong}");
        }
        assert_eq!(
            read("https://example.org/a b"),
            Err(AddressProblem::NotAnAddress)
        );
        let long = format!("https://example.org/{}", "a".repeat(MOST_CHARS));
        assert_eq!(read(&long), Err(AddressProblem::NotAnAddress));
        assert_eq!(
            read("https://someone:hush@example.org/"),
            Err(AddressProblem::Login)
        );
        // An `@` of the path is no login.
        assert!(read("https://example.org/~a@b").is_ok());
        let origin = RecordAddress::new("https://Example.org:8080/a").unwrap();
        assert_eq!(origin.origin(), "address:example.org");
    }

    #[test]
    fn the_work_an_instance_only_names_is_read_at_its_own_address() {
        let instance = format!(
            "<bf:Instance rdf:about=\"{SITE}\">{}<bf:instanceOf>\
             <bf:Work rdf:about=\"https://catalog.example.org/works/3\">\
             <rdfs:label>The river</rdfs:label></bf:Work></bf:instanceOf></bf:Instance>",
            title("O rio")
        );
        let instance = part(&instance);
        assert_eq!(instance.rest, Rest::Work(at("works/3")));
        let work = part(&format!(
            "<bf:Work rdf:about=\"https://catalog.example.org/works/3\">{}\
             <bf:hasInstance rdf:resource=\"{SITE}\"/></bf:Work>",
            title("The river")
        ));
        let read = |received: Option<ReceivedRecord>| {
            let draft = received.unwrap().draft("address:catalog.example.org");
            let new = crate::drafts::approved(&draft.unwrap()).unwrap();
            (new.work_title, new.instance.title)
        };
        let both = instance.clone().record(Some(&work));
        assert_eq!(read(both), ("The river".to_owned(), "O rio".to_owned()));
        // A Work that did not come leaves the Instance as it was read.
        assert_eq!(
            read(instance.record(None)),
            ("O rio".to_owned(), "O rio".to_owned())
        );
    }

    #[test]
    fn the_instances_of_a_work_are_read_on_the_same_host_alone() {
        let cited = |iri: &str| format!("<bf:hasInstance rdf:resource=\"{iri}\"/>");
        let work = |instances: &str| {
            part(&format!(
                "<bf:Work rdf:about=\"https://catalog.example.org/works/3\">{}{instances}</bf:Work>",
                title("The river")
            ))
        };
        let instances: String = (1..=9)
            .map(|n| cited(&format!("https://catalog.example.org/instances/{n}")))
            .collect();
        let other = cited("https://elsewhere.example.net/instances/1");
        let asked = work(&format!("{other}{instances}")).rest;
        assert_eq!(
            asked,
            Rest::Instances(vec![
                at("instances/1"),
                at("instances/2"),
                at("instances/3")
            ])
        );
        let away = work(&other);
        assert_eq!(away.rest, Rest::Nothing);
        assert_eq!(away.record(None), None);
        // Another kind of resource, or no RDF at all.
        let site = at("instances/7");
        let page = b"<!DOCTYPE html><html><p>A page</p></html>".to_vec();
        assert_eq!(RdfPart::read(&site, page), None);
        let agent = part("<bf:Person rdf:about=\"https://catalog.example.org/agents/1\"/>");
        assert_eq!(
            (agent.rest.clone(), agent.record(None)),
            (Rest::Nothing, None)
        );
    }
}
