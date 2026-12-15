CREATE TABLE `currency` (
  `currency` varchar(10) NOT NULL DEFAULT '',
  `symbol` varchar(5) DEFAULT NULL,
  `isocode` varchar(5) DEFAULT NULL,
  `timestamp` timestamp NOT NULL DEFAULT current_timestamp() ON UPDATE current_timestamp(),
  `rate` float(15,5) DEFAULT NULL,
  `active` tinyint(1) DEFAULT NULL,
  `archived` tinyint(1) DEFAULT 0,
  `p_sep_by_space` tinyint(1) DEFAULT 0,
  `p_cs_precedes` tinyint(1) DEFAULT 1,
  PRIMARY KEY (`currency`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;
INSERT INTO `currency` VALUES ('CAD','$',NULL,'2026-02-19 21:04:56',1.02207,0,0,0,1),('EUR','€',NULL,'2026-02-19 21:04:56',0.874,0,0,0,1),('FICT','F$',NULL,'2026-12-14 23:06:30',2.5,0,0,0,1),('GBP','£',NULL,'2026-02-19 21:04:56',1.9929,0,0,0,1),('REAL','R$','','2026-02-19 23:13:33',1,1,0,NULL,0),('USD','$','','2026-02-19 23:13:08',1,NULL,0,NULL,1);
CREATE TABLE `authorised_values` (
  `id` int(11) NOT NULL AUTO_INCREMENT COMMENT 'unique key, used to identify the authorized value',
  `category` varchar(32) NOT NULL DEFAULT '' COMMENT 'key used to identify the authorized value category',
  `authorised_value` varchar(80) NOT NULL DEFAULT '' COMMENT 'code use to identify the authorized value',
  `lib` varchar(200) DEFAULT NULL COMMENT 'authorized value description as printed in the staff interface',
  `lib_opac` varchar(200) DEFAULT NULL COMMENT 'authorized value description as printed in the OPAC',
  `imageurl` varchar(200) DEFAULT NULL COMMENT 'authorized value URL',
  PRIMARY KEY (`id`),
  UNIQUE KEY `av_uniq` (`category`,`authorised_value`),
  KEY `name` (`category`),
  KEY `lib` (`lib`(191)),
  KEY `auth_value_idx` (`authorised_value`),
  CONSTRAINT `authorised_values_authorised_values_category` FOREIGN KEY (`category`) REFERENCES `authorised_value_categories` (`category_name`) ON DELETE CASCADE ON UPDATE CASCADE
) ENGINE=InnoDB AUTO_INCREMENT=1653 DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;
INSERT INTO `authorised_values` VALUES (1473,'VENDOR_PAYMENT_METHOD','card','Card',NULL,NULL),(1474,'VENDOR_PAYMENT_METHOD','bacs','BACS',NULL,NULL),(1652,'VENDOR_TYPE','dist','Distribuidora',NULL,NULL);
CREATE TABLE `aqbooksellers` (
  `id` int(11) NOT NULL AUTO_INCREMENT COMMENT 'primary key and unique identifier assigned by Koha',
  `name` longtext NOT NULL COMMENT 'vendor name',
  `address1` longtext DEFAULT NULL COMMENT 'first line of vendor physical address',
  `address2` longtext DEFAULT NULL COMMENT 'second line of vendor physical address',
  `address3` longtext DEFAULT NULL COMMENT 'third line of vendor physical address',
  `address4` longtext DEFAULT NULL COMMENT 'fourth line of vendor physical address',
  `phone` varchar(30) DEFAULT NULL COMMENT 'vendor phone number',
  `accountnumber` longtext DEFAULT NULL COMMENT 'vendor account number',
  `type` varchar(255) DEFAULT NULL,
  `notes` longtext DEFAULT NULL COMMENT 'order notes',
  `postal` longtext DEFAULT NULL COMMENT 'vendor postal address (all lines)',
  `url` varchar(255) DEFAULT NULL COMMENT 'vendor web address',
  `active` tinyint(4) DEFAULT NULL COMMENT 'is this vendor active (1 for yes, 0 for no)',
  `listprice` varchar(10) DEFAULT NULL COMMENT 'currency code for list prices',
  `invoiceprice` varchar(10) DEFAULT NULL COMMENT 'currency code for invoice prices',
  `gstreg` tinyint(4) DEFAULT NULL COMMENT 'is your library charged tax (1 for yes, 0 for no)',
  `listincgst` tinyint(4) DEFAULT NULL COMMENT 'is tax included in list prices (1 for yes, 0 for no)',
  `invoiceincgst` tinyint(4) DEFAULT NULL COMMENT 'is tax included in invoice prices (1 for yes, 0 for no)',
  `tax_rate` decimal(6,4) DEFAULT NULL COMMENT 'the tax rate the library is charged',
  `discount` float(6,4) DEFAULT NULL COMMENT 'discount offered on all items ordered from this vendor',
  `fax` varchar(50) DEFAULT NULL COMMENT 'vendor fax number',
  `deliverytime` int(11) DEFAULT NULL COMMENT 'vendor delivery time',
  `external_id` varchar(255) DEFAULT NULL COMMENT 'external id of the vendor',
  `payment_method` varchar(255) DEFAULT NULL COMMENT 'the payment method for the vendor',
  PRIMARY KEY (`id`),
  KEY `listprice` (`listprice`),
  KEY `invoiceprice` (`invoiceprice`),
  KEY `name` (`name`(191)),
  CONSTRAINT `aqbooksellers_ibfk_1` FOREIGN KEY (`listprice`) REFERENCES `currency` (`currency`) ON DELETE CASCADE ON UPDATE CASCADE,
  CONSTRAINT `aqbooksellers_ibfk_2` FOREIGN KEY (`invoiceprice`) REFERENCES `currency` (`currency`) ON DELETE CASCADE ON UPDATE CASCADE
) ENGINE=InnoDB AUTO_INCREMENT=7 DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;
INSERT INTO `aqbooksellers` VALUES (1,'Agencia Ficticia de Periodicos','Rua Ficticia, 1',NULL,NULL,NULL,'5555-0100',NULL,NULL,'Assinaturas anuais',NULL,'https://example.org',1,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL),(2,'Livraria Ficticia',NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL),(3,'Editora Ficticia',NULL,NULL,NULL,NULL,NULL,NULL,NULL,'xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx',NULL,NULL,0,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL),(4,'',NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,1,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL),(5,'Distribuidora Ficticia','Rua Dois, 20','Sala 3','','Centro','5555-0200','C-778','dist',NULL,'Caixa Postal 9','https://example.org/loja',1,'REAL','FICT',1,1,0,0.1200,12.5,'5555-0201',15,'X-1','bacs|card'),(6,'Sebo Ficticio',NULL,NULL,NULL,NULL,NULL,NULL,'Sebo',NULL,NULL,NULL,1,NULL,NULL,NULL,NULL,NULL,NULL,-2,NULL,NULL,NULL,NULL);
CREATE TABLE `aqcontacts` (
  `id` int(11) NOT NULL AUTO_INCREMENT COMMENT 'primary key and unique number assigned by Koha',
  `name` varchar(100) DEFAULT NULL COMMENT 'name of contact at vendor',
  `position` varchar(100) DEFAULT NULL COMMENT 'contact person''s position',
  `phone` varchar(100) DEFAULT NULL COMMENT 'contact''s phone number',
  `altphone` varchar(100) DEFAULT NULL COMMENT 'contact''s alternate phone number',
  `fax` varchar(100) DEFAULT NULL COMMENT 'contact''s fax number',
  `email` varchar(100) DEFAULT NULL COMMENT 'contact''s email address',
  `notes` longtext DEFAULT NULL COMMENT 'notes related to the contact',
  `orderacquisition` tinyint(1) NOT NULL DEFAULT 0 COMMENT 'should this contact receive acquisition orders',
  `claimacquisition` tinyint(1) NOT NULL DEFAULT 0 COMMENT 'should this contact receive acquisitions claims',
  `claimissues` tinyint(1) NOT NULL DEFAULT 0 COMMENT 'should this contact receive serial claims',
  `acqprimary` tinyint(1) NOT NULL DEFAULT 0 COMMENT 'is this the primary contact for acquisitions messages',
  `serialsprimary` tinyint(1) NOT NULL DEFAULT 0 COMMENT 'is this the primary contact for serials messages',
  `booksellerid` int(11) NOT NULL,
  PRIMARY KEY (`id`),
  KEY `booksellerid_aqcontacts_fk` (`booksellerid`),
  CONSTRAINT `booksellerid_aqcontacts_fk` FOREIGN KEY (`booksellerid`) REFERENCES `aqbooksellers` (`id`) ON DELETE CASCADE ON UPDATE CASCADE
) ENGINE=InnoDB AUTO_INCREMENT=10 DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;
INSERT INTO `aqcontacts` VALUES (1,'Ana Ficticia','Periodicos','5555-0101','5555-0109',NULL,'ana@example.org','Manhas',0,0,1,0,1,1),(2,'Bia Ficticia',NULL,NULL,NULL,NULL,'bia@example.org, caio@example.org',NULL,1,0,1,0,0,1),(3,'Caio Ficticio',NULL,NULL,NULL,NULL,'caio@example.org',NULL,0,0,0,0,1,1),(4,'Dora Ficticia',NULL,'5555-0104',NULL,NULL,NULL,NULL,0,0,1,0,0,1),(5,NULL,NULL,NULL,NULL,'5555-0108',NULL,NULL,0,0,0,0,0,1),(6,'Edu Ficticio',NULL,NULL,NULL,NULL,'edu@example.org',NULL,0,0,0,1,0,3),(7,'Sem fornecedor',NULL,NULL,NULL,NULL,NULL,NULL,0,0,0,0,0,4),(8,'Gil Ficticio',NULL,NULL,NULL,'5555-0202','gil@example.org',NULL,1,1,0,1,0,5),(9,'Hel Ficticia',NULL,NULL,NULL,NULL,'hel@example.org',NULL,0,0,0,1,0,5);
CREATE TABLE `aqbookseller_aliases` (
  `vendor_alias_id` int(11) NOT NULL AUTO_INCREMENT COMMENT 'primary key and unique identifier assigned by Koha',
  `vendor_id` int(11) NOT NULL COMMENT 'link to the vendor',
  `alias` varchar(255) NOT NULL COMMENT 'the alias',
  PRIMARY KEY (`vendor_alias_id`),
  KEY `aqbookseller_aliases_ibfk_1` (`vendor_id`),
  CONSTRAINT `aqbookseller_aliases_ibfk_1` FOREIGN KEY (`vendor_id`) REFERENCES `aqbooksellers` (`id`) ON DELETE CASCADE ON UPDATE CASCADE
) ENGINE=InnoDB AUTO_INCREMENT=4 DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;
INSERT INTO `aqbookseller_aliases` VALUES (1,5,'Edicoes Serra'),(2,5,'Distribuidora Ficticia'),(3,5,'Acao Cultural');
CREATE TABLE `aqcontract` (
  `contractnumber` int(11) NOT NULL AUTO_INCREMENT,
  `contractstartdate` date DEFAULT NULL,
  `contractenddate` date DEFAULT NULL,
  `contractname` varchar(50) DEFAULT NULL,
  `contractdescription` longtext DEFAULT NULL,
  `booksellerid` int(11) NOT NULL,
  PRIMARY KEY (`contractnumber`),
  KEY `booksellerid_fk1` (`booksellerid`),
  CONSTRAINT `booksellerid_fk1` FOREIGN KEY (`booksellerid`) REFERENCES `aqbooksellers` (`id`) ON DELETE CASCADE ON UPDATE CASCADE
) ENGINE=InnoDB AUTO_INCREMENT=3 DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;
INSERT INTO `aqcontract` VALUES (1,'2027-01-01','2027-12-31','Periodicos 2027','Desconto de 10%',5),(2,'2026-01-01',NULL,'Sem fim',NULL,5);
