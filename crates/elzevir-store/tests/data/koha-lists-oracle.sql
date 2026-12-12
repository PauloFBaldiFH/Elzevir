CREATE TABLE `virtualshelves` (
  `shelfnumber` int(11) NOT NULL AUTO_INCREMENT COMMENT 'unique identifier assigned by Koha',
  `shelfname` varchar(255) DEFAULT NULL COMMENT 'name of the list',
  `owner` int(11) DEFAULT NULL COMMENT 'foreign key linking to the borrowers table (using borrowernumber) for the creator of this list (changed from varchar(80) to int)',
  `public` tinyint(1) NOT NULL DEFAULT 0 COMMENT 'If the list is public',
  `sortfield` varchar(16) DEFAULT 'title' COMMENT 'the field this list is sorted on',
  `lastmodified` timestamp NOT NULL DEFAULT current_timestamp() ON UPDATE current_timestamp() COMMENT 'date and time the list was last modified',
  `created_on` datetime NOT NULL COMMENT 'creation time',
  `allow_change_from_owner` tinyint(1) DEFAULT 1 COMMENT 'can owner change contents?',
  `allow_change_from_others` tinyint(1) DEFAULT 0 COMMENT 'can others change contents?',
  `allow_change_from_staff` tinyint(1) DEFAULT 0 COMMENT 'can staff change contents?',
  `allow_change_from_permitted_staff` tinyint(1) DEFAULT 0 COMMENT 'can staff with edit_public_list_contents permission change contents?',
  PRIMARY KEY (`shelfnumber`),
  KEY `virtualshelves_ibfk_1` (`owner`),
  CONSTRAINT `virtualshelves_ibfk_1` FOREIGN KEY (`owner`) REFERENCES `borrowers` (`borrowernumber`) ON DELETE SET NULL ON UPDATE SET NULL
) ENGINE=InnoDB AUTO_INCREMENT=8 DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;
INSERT INTO `virtualshelves` VALUES (2,'Clube de leitura',5035,0,'author','2026-12-11 22:11:29','2026-12-11 19:11:29',1,1,0,0),(3,'Novidades',5035,1,'dateadded','2026-12-11 22:11:29','2026-12-11 19:11:29',1,0,0,0),(4,'POESIA',5036,0,'itemcallnumber','2026-12-11 22:11:29','2026-12-11 19:11:29',1,0,0,0),(5,'Poesia',5035,0,'copyrightdate','2026-12-11 22:11:29','2026-12-11 19:11:29',1,0,0,0),(6,'Muito longo xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx',5036,0,'title','2026-12-11 22:11:29','2026-12-11 19:11:29',1,0,0,0),(7,'Sem dono',NULL,0,'title','2026-12-11 22:11:29','2026-12-11 19:11:29',1,0,0,0);
CREATE TABLE `virtualshelfcontents` (
  `shelfnumber` int(11) NOT NULL DEFAULT 0 COMMENT 'foreign key linking to the virtualshelves table, defines the list that this record has been added to',
  `biblionumber` int(11) NOT NULL DEFAULT 0 COMMENT 'foreign key linking to the biblio table, defines the bib record that has been added to the list',
  `dateadded` timestamp NOT NULL DEFAULT current_timestamp() ON UPDATE current_timestamp() COMMENT 'date and time this bib record was added to the list',
  `borrowernumber` int(11) DEFAULT NULL COMMENT 'borrower number that created this list entry (only the first one is saved: no need for use in/as key)',
  KEY `shelfnumber` (`shelfnumber`),
  KEY `biblionumber` (`biblionumber`),
  KEY `shelfcontents_ibfk_3` (`borrowernumber`),
  CONSTRAINT `shelfcontents_ibfk_2` FOREIGN KEY (`biblionumber`) REFERENCES `biblio` (`biblionumber`) ON DELETE CASCADE ON UPDATE CASCADE,
  CONSTRAINT `shelfcontents_ibfk_3` FOREIGN KEY (`borrowernumber`) REFERENCES `borrowers` (`borrowernumber`) ON DELETE SET NULL ON UPDATE SET NULL,
  CONSTRAINT `virtualshelfcontents_ibfk_1` FOREIGN KEY (`shelfnumber`) REFERENCES `virtualshelves` (`shelfnumber`) ON DELETE CASCADE ON UPDATE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;
INSERT INTO `virtualshelfcontents` VALUES (2,1,'2026-12-11 22:11:29',5035),(2,2,'2026-12-11 22:11:29',5036),(3,1,'2026-12-11 22:11:29',5035),(3,2,'2026-12-11 22:11:29',5035),(3,3,'2026-12-11 22:11:29',5035),(5,3,'2026-12-11 22:11:29',5035);
CREATE TABLE `virtualshelfshares` (
  `id` int(11) NOT NULL AUTO_INCREMENT COMMENT 'unique key',
  `shelfnumber` int(11) NOT NULL COMMENT 'foreign key for virtualshelves',
  `borrowernumber` int(11) DEFAULT NULL COMMENT 'borrower that accepted access to this list',
  `invitekey` varchar(10) DEFAULT NULL COMMENT 'temporary string used in accepting the invitation to access this list; not-empty means that the invitation has not been accepted yet',
  `sharedate` datetime DEFAULT NULL COMMENT 'date of invitation or acceptance of invitation',
  PRIMARY KEY (`id`),
  KEY `virtualshelfshares_ibfk_1` (`shelfnumber`),
  KEY `virtualshelfshares_ibfk_2` (`borrowernumber`),
  CONSTRAINT `virtualshelfshares_ibfk_1` FOREIGN KEY (`shelfnumber`) REFERENCES `virtualshelves` (`shelfnumber`) ON DELETE CASCADE ON UPDATE CASCADE,
  CONSTRAINT `virtualshelfshares_ibfk_2` FOREIGN KEY (`borrowernumber`) REFERENCES `borrowers` (`borrowernumber`) ON DELETE SET NULL ON UPDATE SET NULL
) ENGINE=InnoDB AUTO_INCREMENT=5 DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;
INSERT INTO `virtualshelfshares` VALUES (1,2,5036,NULL,'2026-12-11 19:11:29'),(2,2,NULL,'fictional-','2026-12-11 19:11:29'),(3,3,NULL,'fictional-','2026-12-11 19:11:29'),(4,4,5035,NULL,'2026-12-11 19:11:29');
