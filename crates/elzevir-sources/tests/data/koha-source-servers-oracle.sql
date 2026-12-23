-- SPDX-License-Identifier: GPL-3.0-or-later
-- Fictional Z39.50 and SRU servers recorded from the Koha oracle for
-- docs/specs/catalog/copy-cataloging.md, items 9 to 9i, with
-- tools/koha-parity/record_servers_switch.pl: Koha's own code stored them, and the comments
-- below say how its two search pages offer them, one by line in their order: the kind of
-- records, the name, the mark, where Koha connects, the query (SRU) or the databases
-- (Z39.50), the record format, and whether it sends a user. No server was contacted. The
-- rows are what the switch reads. The one fictional patron is there because a dump without
-- patrons is refused.
-- Recorded on the oracle (Koha 26.05.06) on 2026-12-23, inside a transaction that was
-- rolled back afterward.
-- biblio	Sem ordem	marked	ordem.example.org 210	A	UNIMARC	no user
-- biblio	Zeta	marked	zeta.example.org 210	livros	USMARC	no user
-- biblio	Alfa	marked	alfa.example.org 210	A	USMARC	user
-- biblio	Alfa	marked	outra.example.org 210	A	USMARC	no user
-- biblio	Outro formato	marked	pica.example.org 210	A	PICAMARC	no user
-- biblio	Beta SRU	marked	http://sru.example.org:210/LCDB	dc.creator="Assis" and bath.isbn="9788535902771" and cql.anywhere="Capitu" and dc.title="Dom Casmurro"	USMARC	no user
-- biblio	Seguro	not marked	https://seguro.example.org:443/view/sru	"Assis" and "9788535902771" and "Capitu" and t="Dom Casmurro"	USMARC	no user
-- biblio	beta	not marked	beta.example.org 2100	livros+teses	USMARC	no user
-- authority	Nomes SRU	marked	http://nomes.example.org:80/auth	p="Assis" and n="Machado" and "Capitu"	USMARC	no user
-- authority	Nomes	marked	zeta.example.org 210	nomes	USMARC	no user
CREATE TABLE `borrowers` (`borrowernumber` int, `surname` text);
INSERT INTO `borrowers` VALUES (1,'Ficticia');
CREATE TABLE `z3950servers` (
  `id` int(11) NOT NULL AUTO_INCREMENT COMMENT 'unique identifier assigned by Koha',
  `host` varchar(255) NOT NULL COMMENT 'target''s host name',
  `port` int(11) DEFAULT NULL COMMENT 'port number used to connect to target',
  `db` varchar(255) DEFAULT NULL COMMENT 'target''s database name',
  `userid` varchar(255) DEFAULT NULL COMMENT 'username needed to log in to target',
  `password` varchar(255) DEFAULT NULL COMMENT 'password needed to log in to target',
  `servername` longtext NOT NULL COMMENT 'name given to the target by the library',
  `checked` smallint(6) DEFAULT NULL COMMENT 'whether this target is checked by default  (1 for yes, 0 for no)',
  `rank` int(11) DEFAULT NULL COMMENT 'where this target appears in the list of targets',
  `syntax` varchar(80) NOT NULL COMMENT 'MARC format provided by this target',
  `timeout` int(11) NOT NULL DEFAULT 0 COMMENT 'number of seconds before Koha stops trying to access this server',
  `servertype` enum('zed','sru') NOT NULL DEFAULT 'zed' COMMENT 'zed means z39.50 server',
  `encoding` mediumtext NOT NULL COMMENT 'characters encoding provided by this target',
  `recordtype` enum('authority','biblio') NOT NULL DEFAULT 'biblio' COMMENT 'server contains bibliographic or authority records',
  `sru_options` varchar(255) DEFAULT NULL COMMENT 'options like sru=get, sru_version=1.1; will be passed to the server via ZOOM',
  `sru_fields` longtext DEFAULT NULL COMMENT 'contains the mapping between the Z3950 search fields and the specific SRU server indexes',
  `add_xslt` longtext DEFAULT NULL COMMENT 'zero or more paths to XSLT files to be processed on the search results',
  `attributes` varchar(255) DEFAULT NULL COMMENT 'additional attributes passed to PQF queries',
  PRIMARY KEY (`id`)
) ENGINE=InnoDB AUTO_INCREMENT=143 DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;
INSERT INTO `z3950servers` VALUES (133,'zeta.example.org',210,'livros',NULL,NULL,'Zeta',1,1,'USMARC',0,'zed','utf8','biblio',NULL,NULL,NULL,NULL),(134,'beta.example.org',2100,'livros+teses',NULL,NULL,'beta',0,10,'USMARC',90,'zed','MARC-8','biblio',NULL,NULL,NULL,NULL),(135,'alfa.example.org',210,'A','ficticio','segredo-ficticio','Alfa',1,2,'USMARC',0,'zed','utf8','biblio',NULL,NULL,NULL,NULL),(136,'outra.example.org',210,'A',NULL,NULL,'Alfa',1,2,'USMARC',0,'zed','utf8','biblio',NULL,NULL,NULL,'@attr 4=1'),(137,'ordem.example.org',210,'A',NULL,NULL,'Sem ordem',1,NULL,'UNIMARC',0,'zed','ISO_5426','biblio',NULL,NULL,NULL,NULL),(138,'pica.example.org',210,'A',NULL,NULL,'Outro formato',1,3,'PICAMARC',0,'zed','utf8','biblio',NULL,NULL,NULL,NULL),(139,'sru.example.org',210,'LCDB',NULL,NULL,'Beta SRU',1,4,'USMARC',0,'sru','utf8','biblio','sru=get,sru_version=1.1','title=dc.title,isbn=bath.isbn,srchany=cql.anywhere,author=dc.creator,subject=dc.subject',NULL,NULL),(140,'https://seguro.example.org',443,'view/sru',NULL,NULL,'Seguro',0,5,'USMARC',0,'sru','utf8','biblio','sru=get,schema=marcxml','title=t,author=','Ficticio.xsl',NULL),(141,'zeta.example.org',210,'nomes',NULL,NULL,'Nomes',1,2,'USMARC',0,'zed','utf8','authority',NULL,NULL,NULL,NULL),(142,'nomes.example.org',80,'auth',NULL,NULL,'Nomes SRU',1,1,'USMARC',0,'sru','utf8','authority',NULL,'nameany=n,authorpersonal=p,uniformtitle=u,title=t',NULL,NULL);
CREATE TABLE `z3950servers_branches` (
  `server_id` int(11) NOT NULL COMMENT 'z3950server id',
  `branchcode` varchar(10) NOT NULL COMMENT 'branch code',
  PRIMARY KEY (`server_id`,`branchcode`),
  KEY `z3950servers_branches_ibfk_2` (`branchcode`),
  CONSTRAINT `z3950servers_branches_ibfk_1` FOREIGN KEY (`server_id`) REFERENCES `z3950servers` (`id`) ON DELETE CASCADE ON UPDATE CASCADE,
  CONSTRAINT `z3950servers_branches_ibfk_2` FOREIGN KEY (`branchcode`) REFERENCES `branches` (`branchcode`) ON DELETE CASCADE ON UPDATE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;
INSERT INTO `z3950servers_branches` VALUES (133,'FICT');
