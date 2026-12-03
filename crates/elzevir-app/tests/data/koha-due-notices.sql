-- Koha's messaging preferences, for fictitious patrons of koha-patrons.sql
-- (docs/specs/circulation/due-notices.md, item 16; automatic-renewal.md, item 18).
CREATE TABLE `message_attributes` (`message_attribute_id` int(11) NOT NULL AUTO_INCREMENT, `message_name` varchar(40) NOT NULL DEFAULT '', `takes_days` tinyint(1) NOT NULL DEFAULT 0, PRIMARY KEY (`message_attribute_id`));
INSERT INTO `message_attributes` VALUES (1,'Item_Due',0),(2,'Advance_Notice',1),(4,'Hold_Filled',0),(9,'Auto_Renewals',0);
CREATE TABLE `borrower_message_preferences` (`borrower_message_preference_id` int(11) NOT NULL AUTO_INCREMENT, `borrowernumber` int(11) DEFAULT NULL, `categorycode` varchar(10) DEFAULT NULL, `message_attribute_id` int(11) DEFAULT 0, `days_in_advance` int(11) DEFAULT NULL, `wants_digest` tinyint(1) NOT NULL DEFAULT 0, PRIMARY KEY (`borrower_message_preference_id`));
INSERT INTO `borrower_message_preferences` VALUES (1,NULL,'ADU',2,3,0),(2,NULL,'ADU',1,NULL,1),(3,1,NULL,2,5,1),(4,2,NULL,2,2,0),(5,6,NULL,1,NULL,0),(6,6,NULL,2,0,0),(7,1,NULL,4,NULL,0),(8,NULL,'INS',2,40,0),(9,NULL,'EST',2,7,0),(10,1,NULL,9,NULL,1);
CREATE TABLE `borrower_message_transport_preferences` (`borrower_message_preference_id` int(11) NOT NULL DEFAULT 0, `message_transport_type` varchar(20) NOT NULL DEFAULT '0', PRIMARY KEY (`borrower_message_preference_id`,`message_transport_type`));
INSERT INTO `borrower_message_transport_preferences` VALUES (1,'email'),(2,'email'),(3,'email'),(3,'sms'),(4,'sms'),(6,'email'),(7,'email'),(8,'email'),(9,'email'),(10,'email');
