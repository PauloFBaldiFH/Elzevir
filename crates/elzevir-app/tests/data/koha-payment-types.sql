-- Koha's payment methods, read after koha-patrons.sql
-- (docs/specs/migration/koha-circulation.md).
DROP TABLE IF EXISTS `authorised_values`;
CREATE TABLE `authorised_values` (
  `id` int(11) NOT NULL AUTO_INCREMENT,
  `category` varchar(32) NOT NULL DEFAULT '',
  `authorised_value` varchar(80) NOT NULL DEFAULT '',
  `lib` varchar(200) DEFAULT NULL,
  `lib_opac` varchar(200) DEFAULT NULL,
  `imageurl` varchar(200) DEFAULT NULL,
  PRIMARY KEY (`id`)
) ENGINE=InnoDB AUTO_INCREMENT=3 DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

LOCK TABLES `authorised_values` WRITE;
INSERT INTO `authorised_values` VALUES (1,'PAYMENT_TYPE','PIX','Pix',NULL,NULL),(2,'PAYMENT_TYPE','DIN','Dinheiro',NULL,NULL);
UNLOCK TABLES;
